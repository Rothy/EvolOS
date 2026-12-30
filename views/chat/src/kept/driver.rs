//! The drivers that a person built and confirmed, or loaded. The stick keeps them next to
//! the views, each in a place of its own.

use super::{Views, record::one_line};
use crate::share::Share;
use alloc::{format, string::String, vec::Vec};
use evolos_driver_files::SharedDriver;
use evolos_protocol::{Bus, DeviceIds, TriedDevice};
use evolos_setup::Origin;

/// Another version gets another number and is left alone.
const VERSION: &str = "evolos driver 1";

pub(crate) struct KeptDriver {
    pub driver: SharedDriver,
    /// `None` if the person built it.
    pub(crate) origin: Option<Origin>,
    pub(super) place: Option<u8>,
    pub(super) is_saved: bool,
    /// How far this version is on its way to everybody.
    pub(crate) share: Option<Share>,
}

impl KeptDriver {
    pub fn ids(&self) -> DeviceIds {
        self.driver.device.ids()
    }
}

impl Views {
    pub fn drivers(&self) -> &[KeptDriver] {
        &self.drivers
    }

    pub fn driver_for(&self, ids: DeviceIds) -> Option<&SharedDriver> {
        let mut all = self.drivers.iter();
        all.find(|it| it.ids() == ids).map(|it| &it.driver)
    }

    /// Where the driver comes from, if it is from the signed list.
    pub(crate) fn origin_of(&self, ids: DeviceIds) -> Option<&Origin> {
        let mut all = self.drivers.iter();
        all.find(|it| it.ids() == ids)?.origin.as_ref()
    }

    pub(crate) fn share_of(&self, ids: DeviceIds) -> Option<&Share> {
        let mut all = self.drivers.iter();
        all.find(|it| it.ids() == ids)?.share.as_ref()
    }

    pub(crate) fn set_share(&mut self, ids: DeviceIds, share: Share) {
        if let Some(kept) = self.drivers.iter_mut().find(|it| it.ids() == ids) {
            kept.share = Some(share);
        }
    }

    pub(crate) fn driver_shares(&mut self) -> impl Iterator<Item = &mut Share> {
        self.drivers.iter_mut().filter_map(|it| it.share.as_mut())
    }

    /// Takes the place of the last driver for this device.
    pub fn keep_driver(&mut self, driver: SharedDriver) {
        self.keep_one(driver, None);
    }

    pub(crate) fn keep_listed_driver(&mut self, driver: SharedDriver, origin: Origin) {
        self.keep_one(driver, Some(origin));
    }

    fn keep_one(&mut self, mut driver: SharedDriver, origin: Option<Origin>) {
        driver.device.name = one_line(&driver.device.name);
        let new = KeptDriver {
            driver,
            origin,
            place: None,
            is_saved: false,
            share: None,
        };
        match self.drivers.iter_mut().find(|it| it.ids() == new.ids()) {
            Some(old) => {
                let place = old.place;
                *old = KeptDriver { place, ..new };
            }
            None => {
                let place = match self.has_room() {
                    true => None,
                    false => self.make_room(None),
                };
                self.drivers.push(KeptDriver { place, ..new });
            }
        }
    }

    pub fn remove_driver(&mut self, ids: DeviceIds) {
        let of_it = self.drivers.iter().filter(|it| it.ids() == ids);
        self.freed.extend(of_it.filter_map(|it| it.place));
        self.drivers.retain(|it| it.ids() != ids);
    }

    pub(super) fn driver_arrived(
        &mut self,
        place: u8,
        driver: SharedDriver,
        origin: Option<Origin>,
    ) {
        if self.freed.contains(&place) {
            return;
        }
        let new = KeptDriver {
            driver,
            origin,
            place: Some(place),
            is_saved: true,
            share: None,
        };
        let is_old = |it: &KeptDriver| it.place == new.place || it.ids() == new.ids();
        match self.drivers.iter_mut().find(|it| is_old(it)) {
            Some(old) if old.is_saved => *old = new,
            Some(newer) => newer.place = new.place,
            None => self.drivers.push(new),
        }
    }
}

pub(super) fn write(kept: &KeptDriver) -> Vec<u8> {
    let driver = &kept.driver;
    let device = &driver.device;
    let (documents, description) = (&driver.documents, &driver.description);
    let mut text = format!(
        "{VERSION}\nname {}\n{} {:04x} {:04x}\nlengths {} {} {}\n",
        device.name,
        device.bus.name(),
        device.vendor,
        device.product,
        documents.len(),
        description.len(),
        driver.guesses.len(),
    );
    if !device.evolos.is_empty() {
        text += &format!("evolos {}\n", one_line(&device.evolos));
    }
    if let Some(Origin { publisher, version }) = &kept.origin {
        text += &format!("from {version} {}\n", one_line(publisher));
    }
    text += "\n";
    for part in [documents, description, &driver.guesses, &driver.program] {
        text += part;
    }
    text.into_bytes()
}

/// Lines that this version does not know are left out.
pub(super) fn read(data: &[u8]) -> Option<(SharedDriver, Option<Origin>)> {
    let text = core::str::from_utf8(data).ok()?;
    let (head, mut rest) = text.split_once("\n\n")?;
    let mut lines = head.lines();
    if lines.next()? != VERSION {
        return None;
    }
    let mut device = TriedDevice {
        works: true,
        ..TriedDevice::default()
    };
    let mut lengths = None;
    let mut origin = None;
    for line in lines {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        let mut values = value.split(' ');
        match key {
            "name" => device.name = one_line(value),
            "evolos" => device.evolos = one_line(value),
            "usb" | "pci" => {
                if key == "pci" {
                    device.bus = Bus::Pci;
                }
                let mut id = || u16::from_str_radix(values.next()?, 16).ok();
                (device.vendor, device.product) = (id()?, id()?);
            }
            "lengths" => {
                let mut length = || values.next()?.parse::<usize>().ok();
                lengths = Some([length()?, length()?, length()?]);
            }
            "from" => {
                let (version, publisher) = value.split_once(' ')?;
                origin = Some(Origin {
                    publisher: one_line(publisher),
                    version: version.parse().ok()?,
                });
            }
            _ => {}
        }
    }
    let mut parts = [const { String::new() }; 3];
    for (part, length) in parts.iter_mut().zip(lengths?) {
        let (this, others) = rest.split_at_checked(length)?;
        *part = this.into();
        rest = others;
    }
    let [documents, description, guesses] = parts;
    let is_whole = device.vendor != 0 && !rest.is_empty();
    let driver = SharedDriver {
        device,
        documents,
        description,
        guesses,
        program: rest.into(),
    };
    is_whole.then_some((driver, origin))
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::{ViewsEvent, ViewsRequest};
    use evolos_saved::{MAX_VIEW, MAX_VIEWS};

    fn driver(product: u16, program: &str) -> SharedDriver {
        SharedDriver {
            device: TriedDevice {
                bus: Bus::Usb,
                vendor: 0x08E6,
                product,
                name: "Reader ü".into(),
                works: true,
                evolos: "0.8.0".into(),
            },
            documents: "sys/dev/a.c\n\nsys/dev/b.c".into(),
            description: "How it wörks".into(),
            guesses: String::new(),
            program: program.into(),
        }
    }

    /// The places that a stick would hold after these requests.
    fn write_to(stick: &mut [Vec<u8>], requests: Vec<ViewsRequest>) {
        let mut parts = Vec::new();
        for ViewsRequest::Save { place, data, last } in requests {
            parts.extend(data);
            if last {
                stick[usize::from(place)] = core::mem::take(&mut parts);
            }
        }
    }

    fn from(stick: &[Vec<u8>]) -> Views {
        let mut views = Views::default();
        views.connected();
        for (place, data) in (0..).zip(stick) {
            if !data.is_empty() {
                let (data, last) = (data.clone(), true);
                views.event(ViewsEvent::Content { place, data, last });
            }
        }
        views.event(ViewsEvent::AllSent);
        views
    }

    #[test]
    fn a_driver_stays_until_it_is_removed() {
        let mut stick = vec![Vec::new(); MAX_VIEWS];
        let mut views = from(&stick);
        views.keep_driver(driver(1, "first()"));
        views.keep_driver(driver(2, "other()"));
        write_to(&mut stick, views.take_requests());
        let mut views = from(&stick);
        assert!(views.foreign.is_empty());
        assert_eq!(
            views.driver_for(DeviceIds::usb(0x08E6, 1)),
            Some(&driver(1, "first()"))
        );
        assert_eq!(views.driver_for(DeviceIds::usb(0x08E6, 3)), None);

        views.keep_driver(driver(1, "second()"));
        write_to(&mut stick, views.take_requests());
        let mut views = from(&stick);
        assert_eq!(
            views.driver_for(DeviceIds::usb(0x08E6, 1)),
            Some(&driver(1, "second()"))
        );
        assert_eq!(views.drivers().len(), 2);

        views.remove_driver(DeviceIds::usb(0x08E6, 1));
        let requests = views.take_requests();
        assert_eq!(requests.len(), 1);
        write_to(&mut stick, requests);
        assert!(stick[0].is_empty());
        let views = from(&stick);
        assert_eq!(views.driver_for(DeviceIds::usb(0x08E6, 1)), None);
        assert!(views.driver_for(DeviceIds::usb(0x08E6, 2)).is_some());
    }

    #[test]
    fn the_same_numbers_on_another_bus_are_another_device() {
        let mut stick = vec![Vec::new(); MAX_VIEWS];
        let mut views = from(&stick);
        let mut card = driver(1, "card()");
        card.device.bus = Bus::Pci;
        views.keep_driver(driver(1, "reader()"));
        views.keep_driver(card.clone());
        write_to(&mut stick, views.take_requests());
        let mut views = from(&stick);
        assert_eq!(views.drivers().len(), 2);
        assert_eq!(views.driver_for(card.device.ids()), Some(&card));
        views.remove_driver(card.device.ids());
        assert!(views.driver_for(DeviceIds::usb(0x08E6, 1)).is_some());
    }

    #[test]
    fn a_driver_from_the_list_stays_one() {
        let mut stick = vec![Vec::new(); MAX_VIEWS];
        let mut views = from(&stick);
        let origin = Origin {
            publisher: "EvolOS".into(),
            version: 2,
        };
        let program = "x".repeat(60 << 10);
        let mut loaded = driver(1, &program);
        (loaded.documents, loaded.description) = Default::default();
        views.keep_listed_driver(loaded.clone(), origin.clone());
        write_to(&mut stick, views.take_requests());
        assert_eq!(views.take_too_large(), None);
        let mut views = from(&stick);
        assert_eq!(views.drivers()[0].driver, loaded);
        assert_eq!(views.drivers()[0].origin, Some(origin));

        views.keep_driver(driver(1, "own()"));
        write_to(&mut stick, views.take_requests());
        assert_eq!(from(&stick).origin_of(DeviceIds::usb(0x08E6, 1)), None);
    }

    #[test]
    fn a_storage_that_starts_again_brings_nothing_old_back() {
        let mut stick = vec![Vec::new(); MAX_VIEWS];
        let mut views = from(&stick);
        views.keep_driver(driver(1, "first()"));
        views.keep_driver(driver(2, "other()"));
        write_to(&mut stick, views.take_requests());
        views.connected();
        views.keep_driver(driver(1, "second()"));
        views.remove_driver(DeviceIds::usb(0x08E6, 2));
        for place in [0, 1] {
            let data = stick[usize::from(place)].clone();
            let last = true;
            views.event(ViewsEvent::Content { place, data, last });
        }
        views.event(ViewsEvent::AllSent);
        assert_eq!(views.drivers().len(), 1);
        write_to(&mut stick, views.take_requests());
        let views = from(&stick);
        assert_eq!(
            views.driver_for(DeviceIds::usb(0x08E6, 1)),
            Some(&driver(1, "second()"))
        );
        assert_eq!(views.drivers().len(), 1);
    }

    #[test]
    fn a_driver_has_room_next_to_many_views() {
        let mut stick = vec![Vec::new(); MAX_VIEWS];
        let mut views = from(&stick);
        for number in 0..MAX_VIEWS {
            let name = format!("View {number}");
            let new = super::super::NewView {
                text: name.clone(),
                name,
                icon: String::new(),
                entry: None,
            };
            views.keep(new, None, None);
        }
        views.keep_driver(driver(1, "go()"));
        assert_eq!(views.sorted(None).len(), MAX_VIEWS - 1);
        write_to(&mut stick, views.take_requests());
        assert!(from(&stick).driver_for(DeviceIds::usb(0x08E6, 1)).is_some());
        assert_eq!(views.take_too_large(), None);

        views.keep_driver(driver(1, &"x".repeat(MAX_VIEW)));
        assert_eq!(views.take_requests(), []);
        assert_eq!(views.take_too_large().unwrap(), "Reader ü");
        assert!(views.driver_for(DeviceIds::usb(0x08E6, 1)).is_some());
    }

    #[test]
    fn nothing_on_the_stick_can_do_harm() {
        let mut views = Views::default();
        views.keep_driver(driver(1, "go()"));
        let good = write(&views.drivers[0]);
        assert_eq!(read(&good), Some((driver(1, "go()"), None)));
        for length in 0..good.len() - "o()".len() {
            assert_eq!(read(&good[..length]), None, "{length}");
        }
        let head = "evolos driver 1\nname A\nusb 08e6 0001\n";
        for rest in [
            "\ngo()",
            "lengths 1 1\n\ngo()",
            "lengths 1 1 99999999999999999999\n\ngo()",
            "lengths 9 9 9\n\ngo()",
            "lengths 1 0 0\n\nügo()",
            "lengths 0 0 0\nusb 1ffff 1\n\ngo()",
            "lengths 0 0 0\nusb 0000 0001\n\ngo()",
            "lengths 0 0 0\nfrom EvolOS\n\ngo()",
        ] {
            assert_eq!(read(format!("{head}{rest}").as_bytes()), None, "{rest}");
        }
        let newer = format!("{head}color red\nlengths 0 0 0\n\ngo()");
        assert_eq!(read(newer.as_bytes()).unwrap().0.program, "go()");
    }
}
