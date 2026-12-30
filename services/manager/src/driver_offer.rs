//! Decides which drivers from the signed list a person may load. The cell that
//! loads them and the chat that asks are both not believed.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{
    Bus, DeviceIds, DriverNews, DriverProblem, DriverWish, ListedDriver, MAX_SOURCE, UpdateOrder,
};
use evolos_release::{
    DRIVERS_NAMESPACE, DriverEntry, DriverList, MAX_PROGRAM, PublicKey, Refusal, open,
};

/// Whose keys [`trusted`](crate::offer::trusted) returns. A list that names
/// somebody else would give the person a wrong name.
const PUBLISHER: &str = "EvolOS";

const _: () = assert!(MAX_PROGRAM as usize <= MAX_SOURCE);

#[derive(Default)]
pub struct DriverOffer {
    /// The last one that was fine.
    list: Option<DriverList>,
    /// An older one is not accepted any more.
    seen: u32,
    wish: Option<Wish>,
}

enum Wish {
    Find,
    Load(DriverEntry),
}

impl DriverOffer {
    /// What `updates` has to load for it.
    pub fn wish(&mut self, wish: DriverWish) -> Result<UpdateOrder, DriverProblem> {
        if self.wish.is_some() {
            return Err(DriverProblem::Busy);
        }
        match wish {
            DriverWish::Find { seen } => {
                self.seen = self.seen.max(seen);
                self.wish = Some(Wish::Find);
                Ok(UpdateOrder::Drivers)
            }
            DriverWish::Load { name, version } => {
                let list = self.list.as_ref();
                let entry = list.and_then(|list| list.named(&name, version));
                let entry = entry.filter(|entry| entry.is_usable());
                let entry = entry.ok_or(DriverProblem::Unusable)?.clone();
                let (file, bytes) = (entry.file(), entry.bytes);
                self.wish = Some(Wish::Load(entry));
                Ok(UpdateOrder::Driver { file, bytes })
            }
        }
    }

    /// `updates` is gone or new, and knows nothing about it.
    pub fn lost(&mut self) -> Option<DriverNews> {
        self.wish.take()?;
        Some(DriverNews::Failed(DriverProblem::Unreachable))
    }

    /// What to tell the chat. With [`DriverNews::Loaded`], the data is the program.
    pub fn fetched(
        &mut self,
        data: Result<&[u8], DriverProblem>,
        trusted: &[PublicKey],
        devices: impl Iterator<Item = DeviceIds>,
    ) -> Vec<DriverNews> {
        let news = match (self.wish.take(), data) {
            (None, _) => return Vec::new(),
            (Some(Wish::Find), Err(DriverProblem::NoList)) => {
                DriverNews::Checked { number: self.seen }
            }
            (Some(_), Err(DriverProblem::NoList)) => DriverNews::Failed(DriverProblem::Unreachable),
            (Some(_), Err(problem)) => DriverNews::Failed(problem),
            (Some(Wish::Load(entry)), Ok(program)) => match entry.fits(program) {
                true => DriverNews::Loaded { bytes: entry.bytes },
                false => DriverNews::Failed(DriverProblem::WrongFile),
            },
            (Some(Wish::Find), Ok(data)) => match check(data, trusted, self.seen) {
                Ok(list) => return self.found(list, devices),
                Err(problem) => DriverNews::Failed(problem),
            },
        };
        [news].into()
    }

    fn found(
        &mut self,
        list: DriverList,
        devices: impl Iterator<Item = DeviceIds>,
    ) -> Vec<DriverNews> {
        let mut known = Vec::new();
        let mut news = Vec::new();
        for ids in devices {
            if known.contains(&ids) {
                continue;
            }
            known.push(ids);
            let DeviceIds {
                bus,
                vendor,
                product,
            } = ids;
            let entry = match bus {
                Bus::Usb => list.for_usb((vendor, product)),
                Bus::Pci => list.for_pci((vendor, product)),
            };
            if let Some(entry) = entry {
                news.push(DriverNews::Found(ListedDriver {
                    name: entry.name.clone(),
                    version: entry.version,
                    publisher: list.publisher.clone(),
                    bus,
                    vendor,
                    product,
                    bytes: entry.bytes,
                    tested: entry.tested.clone(),
                    needs_newer: !entry.is_usable(),
                }));
            }
        }
        self.seen = list.number;
        news.push(DriverNews::Checked {
            number: list.number,
        });
        self.list = Some(list);
        news
    }
}

fn check(data: &[u8], trusted: &[PublicKey], seen: u32) -> Result<DriverList, DriverProblem> {
    let text = open(data, DRIVERS_NAMESPACE, trusted);
    let text = text.map_err(|_: Refusal| DriverProblem::Signature)?;
    let list = DriverList::read(text).filter(|list| list.publisher == PUBLISHER);
    let list = list.ok_or(DriverProblem::Unusable)?;
    if list.number < seen {
        return Err(DriverProblem::Older);
    }
    Ok(list)
}

/// For the log.
pub fn describe(news: &DriverNews) -> String {
    match news {
        DriverNews::Found(driver) => {
            format!("the list has the driver {} {}", driver.name, driver.version)
        }
        DriverNews::Checked { number } => format!("the list of drivers has number {number}"),
        DriverNews::Loaded { .. } => "a driver from the list is loaded".into(),
        DriverNews::Failed(problem) => format!("no driver from the list: {problem:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All signed with this key, whose private half is gone. The lists have
    /// number 5.
    const KEY: &str = include_str!("../tests/drivers-key.pub");
    const LIST: &[u8] = include_bytes!("../tests/drivers.txt");
    const AS_VERSION: &[u8] = include_bytes!("../tests/drivers-as-version.txt");
    const OF_OTHERS: &[u8] = include_bytes!("../tests/drivers-of-others.txt");
    const READER: DeviceIds = DeviceIds::usb(0x08E6, 0x4433);
    const LAMP: DeviceIds = DeviceIds::usb(0x08E6, 1);

    fn find(offer: &mut DriverOffer, seen: u32, data: &[u8]) -> Vec<DriverNews> {
        let order = offer.wish(DriverWish::Find { seen });
        assert_eq!(order, Ok(UpdateOrder::Drivers));
        // The same numbers inside of the PC are another device.
        let inside = DeviceIds::pci(READER.vendor, READER.product);
        let devices = [LAMP, READER, DeviceIds::usb(1, 1), READER, inside];
        offer.fetched(Ok(data), &keys(), devices.into_iter())
    }

    fn keys() -> Vec<PublicKey> {
        KEY.lines().filter_map(PublicKey::read).collect()
    }

    fn load(name: &str, version: u32) -> DriverWish {
        let name = name.into();
        DriverWish::Load { name, version }
    }

    fn failed(problem: DriverProblem) -> Vec<DriverNews> {
        [DriverNews::Failed(problem)].into()
    }

    #[test]
    fn a_person_hears_about_every_device_that_is_there() {
        let mut offer = DriverOffer::default();
        let news = find(&mut offer, 4, LIST);
        let [
            DriverNews::Found(lamp),
            DriverNews::Found(reader),
            DriverNews::Checked { number: 5 },
        ] = &news[..]
        else {
            panic!("{news:?}");
        };
        assert_eq!(reader.ids(), READER);
        assert_eq!((&*reader.name, &*reader.publisher), ("reader", "EvolOS"));
        assert_eq!(reader.tested.as_deref(), Some("0.1.0"));
        assert!(!reader.needs_newer && lamp.needs_newer);
        assert_eq!(lamp.tested, None);
    }

    #[test]
    fn a_device_inside_the_pc_gets_its_driver_too() {
        let sum = "0".repeat(64);
        let list = format!(
            "EvolOS drivers 1\nnumber 6\npublisher EvolOS\ndriver card\nversion 1\n\
             interface 1\npci 08e6:4433\nrights device device-memory\nuntested\nfile 4 {sum}\n"
        );
        let list = DriverList::read(&list).unwrap();
        let mut offer = DriverOffer::default();
        let inside = DeviceIds::pci(READER.vendor, READER.product);
        let news = offer.found(list, [READER, inside].into_iter());
        let [DriverNews::Found(card), DriverNews::Checked { number: 6 }] = &news[..] else {
            panic!("{news:?}");
        };
        assert_eq!(card.ids(), inside);
        assert!(!card.needs_newer);
        assert!(offer.wish(load("card", 1)).is_ok());
    }

    #[test]
    fn only_the_listed_program_is_loaded() {
        let mut offer = DriverOffer::default();
        find(&mut offer, 0, LIST);
        for (program, news) in [
            (&b"go()"[..], DriverNews::Loaded { bytes: 4 }),
            (b"no()", DriverNews::Failed(DriverProblem::WrongFile)),
            (b"go();", DriverNews::Failed(DriverProblem::WrongFile)),
            (b"", DriverNews::Failed(DriverProblem::WrongFile)),
        ] {
            let order = offer.wish(load("reader", 2)).unwrap();
            let file = "reader-2.js".into();
            assert_eq!(order, UpdateOrder::Driver { file, bytes: 4 });
            let nobody = core::iter::empty();
            assert_eq!(offer.fetched(Ok(program), &keys(), nobody), [news]);
        }
        for wish in [load("reader", 1), load("disk", 2), load("lamp", 2)] {
            assert_eq!(offer.wish(wish), Err(DriverProblem::Unusable));
        }
    }

    #[test]
    fn nothing_can_be_loaded_before_a_list_was_checked() {
        let mut offer = DriverOffer::default();
        assert_eq!(offer.wish(load("reader", 2)), Err(DriverProblem::Unusable));
        find(&mut offer, 0, AS_VERSION);
        assert_eq!(offer.wish(load("reader", 2)), Err(DriverProblem::Unusable));
    }

    #[test]
    fn an_older_list_is_refused_although_it_is_signed() {
        let mut offer = DriverOffer::default();
        assert_eq!(find(&mut offer, 6, LIST), failed(DriverProblem::Older));
        // The chat can forget the number, this cell does not.
        assert_eq!(find(&mut offer, 0, LIST), failed(DriverProblem::Older));
        let mut offer = DriverOffer::default();
        assert_eq!(find(&mut offer, 5, LIST).len(), 3);
        assert_eq!(find(&mut offer, 5, LIST).len(), 3, "nothing changed");
    }

    #[test]
    fn a_false_signature_is_refused() {
        let mut changed = LIST.to_vec();
        let place = changed.windows(6).position(|word| word == b"tested");
        changed[place.unwrap() + 7] = b'9';
        for data in [&changed, AS_VERSION, b"", &LIST[..99]] {
            let news = find(&mut DriverOffer::default(), 0, data);
            assert_eq!(news, failed(DriverProblem::Signature));
        }
        let mut offer = DriverOffer::default();
        offer.wish(DriverWish::Find { seen: 0 }).unwrap();
        let news = offer.fetched(Ok(LIST), &[], core::iter::empty());
        assert_eq!(news, failed(DriverProblem::Signature));
    }

    #[test]
    fn nobody_can_use_the_name_of_another_publisher() {
        let news = find(&mut DriverOffer::default(), 0, OF_OTHERS);
        assert_eq!(news, failed(DriverProblem::Unusable));
    }

    #[test]
    fn one_wish_at_a_time_has_one_answer() {
        let mut offer = DriverOffer::default();
        let nobody = core::iter::empty;
        assert_eq!(offer.fetched(Ok(LIST), &keys(), nobody()), []);
        assert_eq!(offer.lost(), None);
        for (problem, news) in [
            (DriverProblem::NoList, DriverNews::Checked { number: 3 }),
            (
                DriverProblem::Offline,
                DriverNews::Failed(DriverProblem::Offline),
            ),
        ] {
            offer.wish(DriverWish::Find { seen: 3 }).unwrap();
            let second = offer.wish(DriverWish::Find { seen: 9 });
            assert_eq!(second, Err(DriverProblem::Busy));
            assert_eq!(offer.fetched(Err(problem), &keys(), nobody()), [news]);
        }
        offer.wish(DriverWish::Find { seen: 3 }).unwrap();
        let failed = DriverNews::Failed(DriverProblem::Unreachable);
        assert_eq!(offer.lost(), Some(failed));
        assert_eq!(offer.lost(), None);
    }
}
