//! Drivers from the signed list, offered at a device that has none or an older
//! one. The program around Setup looks for them and loads them.

use alloc::{format, string::String, vec::Vec};
use evolos_elements::scene::{Button, Look};
use evolos_protocol::{DeviceIds, DriverProblem, ListedDriver, UsbDevice};

use super::{DriverState, KeptDriver, Origin, plain, title};
use crate::{Action, Setup, state::Question};

const LOAD_NEW: &str = "Load new version";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Search {
    /// This EvolOS trusts nobody who signs drivers.
    #[default]
    Impossible,
    Ready,
    Looking,
    /// What it found is offered.
    Done,
    Failed(DriverProblem),
    /// The driver for these numbers.
    Loading(DeviceIds),
    NotLoaded(DeviceIds, DriverProblem),
    /// A newer version has to show that it keeps running.
    Trying(DeviceIds),
    /// It did not, so the older one runs again.
    WentBack(DeviceIds),
}

#[derive(Default)]
pub(crate) struct Listed {
    search: Search,
    offers: Vec<ListedDriver>,
    agreed: Option<ListedDriver>,
}

impl Listed {
    fn offer(&self, ids: DeviceIds) -> Option<&ListedDriver> {
        let mut offers = self.offers.iter();
        offers.find(|it| it.ids() == ids)
    }

    /// How it stands for a device without a driver, and what to do about it.
    pub fn at_device<'a>(&self, index: usize, ids: DeviceIds) -> At<'a> {
        const LOAD: &str = "Load driver";
        let look = Some(Button::new(
            Some(Action::LookForDriver(index)),
            "Look for a driver",
            Look::Outlined,
        ));
        let load = Some(Button::new(
            Some(Action::LoadDriver(index)),
            LOAD,
            Look::Strong,
        ));
        let wait = Some(Button::new(None, LOAD, Look::Strong));
        let is_loading = self.is_busy();
        let (text, button) = match (self.search, self.offer(ids)) {
            (Search::Impossible, _) => (None, None),
            (Search::Loading(it), _) if it == ids => {
                (Some("EvolOS loads the driver for it."), wait)
            }
            (Search::NotLoaded(it, problem), Some(_)) if it == ids => (Some(why(problem)), load),
            (_, Some(offer)) if offer.needs_newer => (
                Some("There is a driver for it, but it needs a newer version of EvolOS."),
                None,
            ),
            (_, Some(_)) => (
                Some("There is a driver for it in the list of EvolOS."),
                if is_loading { wait } else { load },
            ),
            (Search::Ready | Search::NotLoaded(..) | Search::WentBack(..), None) => (None, look),
            (Search::Loading(..) | Search::Trying(..), None) => (None, None),
            (Search::Looking, None) => (Some("EvolOS looks for a driver for it."), look),
            (Search::Done, None) => (Some("EvolOS found no driver for it yet."), look),
            (Search::Failed(problem), None) => (Some(why(problem)), look),
        };
        At { text, button }
    }

    fn is_busy(&self) -> bool {
        matches!(self.search, Search::Loading(..) | Search::Trying(..))
    }

    /// What the list has for a driver that came from it.
    fn newer<'a>(&'a self, kept: &'a KeptDriver) -> Option<(&'a Origin, &'a ListedDriver)> {
        let origin = kept.origin.as_ref()?;
        let offer = self.offer(kept.device.ids())?;
        origin.is_older_than(offer).then_some((origin, offer))
    }

    /// How it stands with a newer version of a kept driver.
    pub fn at_kept<'a>(
        &self,
        index: usize,
        kept: &KeptDriver,
        state: DriverState,
    ) -> Option<AtKept<'a>> {
        let (origin, offer) = self.newer(kept)?;
        let (old, new) = (origin.version, offer.version);
        let ids = kept.device.ids();
        let load = (!self.is_busy()).then_some(Action::LoadDriver(index));
        let mut button = Some(Button::new(load, LOAD_NEW, Look::Strong));
        let text = match self.search {
            Search::Impossible => return None,
            Search::Trying(it) if it == ids => {
                let text = format!("Version {new} starts. EvolOS keeps it if it runs.");
                return Some(AtKept::Instead(text));
            }
            Search::Loading(it) if it == ids => {
                format!("EvolOS loads version {new}.")
            }
            Search::NotLoaded(it, problem) if it == ids => why(problem).into(),
            Search::WentBack(it) if it == ids => {
                format!("Version {new} did not keep running, so version {old} is back.")
            }
            _ if offer.needs_newer => {
                button = None;
                format!("Version {new} needs a newer version of EvolOS.")
            }
            _ => format!("The list of EvolOS has version {new}."),
        };
        // The workshop has the device, or no cell is free to try it.
        let is_stuck = matches!(state, DriverState::OnTrial | DriverState::Waiting);
        Some(AtKept::Also(text, button.filter(|_| !is_stuck)))
    }
}

pub(crate) enum AtKept<'a> {
    /// Of how the driver is, because that is about the old version.
    Instead(String),
    Also(String, Option<Button<'a, Action>>),
}

pub(crate) struct At<'a> {
    pub text: Option<&'static str>,
    pub button: Option<Button<'a, Action>>,
}

fn why(problem: DriverProblem) -> &'static str {
    match problem {
        DriverProblem::Offline => "This PC is not connected to the internet.",
        DriverProblem::Unreachable => "GitHub is out of reach. Try again later.",
        DriverProblem::Clock => "The clock of this PC is wrong. Check the time in Setup first.",
        DriverProblem::Signature => {
            "The list of drivers is not genuine, so EvolOS does not use it."
        }
        DriverProblem::Unusable => {
            "This EvolOS cannot read the list of drivers. A newer version may be able to."
        }
        DriverProblem::Older => {
            "EvolOS got an older list of drivers than last time and does not use it."
        }
        DriverProblem::WrongFile => {
            "The driver is not what the list says, so EvolOS does not use it."
        }
        DriverProblem::Busy => "EvolOS loads something else. Try again when it is done.",
        DriverProblem::NoList => "EvolOS found no driver for it yet.",
    }
}

impl Setup {
    /// How the search is, and all drivers that it found.
    pub fn show_listed(&mut self, search: Search, offers: Vec<ListedDriver>) {
        self.drivers.listed.search = search;
        self.drivers.listed.offers = offers;
        self.check_load_question();
    }

    /// Takes the question back if there is nothing to load any more.
    pub(super) fn check_load_question(&mut self) {
        if let Some(&Question::LoadDriver(ids)) = self.question.as_ref()
            && self.loadable(ids).is_none()
        {
            self.question = None;
        }
    }

    /// What the list has for a device without a driver or with an older one.
    fn loadable(&self, ids: DeviceIds) -> Option<&ListedDriver> {
        match self.kept_driver(ids) {
            Some(kept) => self.drivers.listed.newer(kept).map(|(_, offer)| offer),
            None => self.drivers.listed.offer(ids),
        }
    }

    /// Whether the list has a driver for these numbers.
    pub fn has_offer(&self, ids: DeviceIds) -> bool {
        self.drivers.listed.offer(ids).is_some()
    }

    /// The driver that the person agreed to load.
    pub fn take_agreed(&mut self) -> Option<ListedDriver> {
        self.drivers.listed.agreed.take()
    }

    pub(crate) fn ask_to_load(&mut self, index: usize) {
        if let Some(device) = self.drivers.unused.get(index)
            && let ids = device.ids()
            && self.loadable(ids).is_some_and(|it| !it.needs_newer)
        {
            self.ask(Question::LoadDriver(ids));
        }
    }

    /// Loads what the list has for the device, or looks for it first.
    pub(crate) fn button_to_load(&self, index: usize, ids: DeviceIds) -> Result<Action, String> {
        use DriverState::{OnTrial, Waiting};
        let listed = &self.drivers.listed;
        let state = self.drivers.states.get(index).copied().flatten();
        Err(match self.loadable(ids) {
            _ if listed.search == Search::Impossible => {
                "This EvolOS has no list of drivers.".into()
            }
            _ if listed.is_busy() => why(DriverProblem::Busy).into(),
            Some(offer) if offer.needs_newer => {
                "There is a driver for it, but it needs a newer version of EvolOS.".into()
            }
            Some(_) if matches!(state, Some(OnTrial | Waiting)) => {
                "Its driver is being tried now.".into()
            }
            Some(_) => return Ok(Action::LoadDriver(index)),
            None if state.is_some() => {
                "You have a driver for it, and the list has no newer one.".into()
            }
            None => return Ok(Action::LookForDriver(index)),
        })
    }

    pub(crate) fn agree_to_load(&mut self, ids: DeviceIds) {
        self.drivers.listed.agreed = self.loadable(ids).cloned();
    }

    pub(crate) fn load_question(&self, wanted: DeviceIds) -> Option<LoadQuestion> {
        let offer = self.loadable(wanted)?;
        let kept = self.kept_driver(wanted);
        let old = kept.and_then(|it| it.origin.as_ref()).map(|it| it.version);
        let is_it = |name: &&str| !name.is_empty();
        let mut devices = self.drivers.unused.iter();
        let device = devices.find(|it| it.ids() == wanted);
        let name = device.map(|it| it.name.as_str()).filter(is_it);
        let (name, ids) = title(name.unwrap_or_default(), wanted);
        let new = offer.version;
        let (title, text, yes) = match old {
            Some(old) => (
                format!("Load version {new} of the driver for {name}?"),
                format!(
                    "It takes the place of version {old}. If it does not keep running, version \
                     {old} comes back."
                ),
                LOAD_NEW,
            ),
            None => (
                format!("Load the driver for {name}?"),
                "EvolOS keeps it and starts it with the device. You can remove it at any time."
                    .into(),
                "Load driver",
            ),
        };
        Some(LoadQuestion {
            title,
            facts: facts(offer, ids, old, device),
            text,
            risk: device.is_some_and(reaches_all_memory).then_some(RISK),
            yes,
        })
    }
}

/// As the workshop says it.
const RISK: &str = "On this PC, a mistake in the driver can reach all memory. If the settings of \
                    the firmware offer Intel VT-d, it is safer to turn it on first.";

fn reaches_all_memory(device: &UsbDevice) -> bool {
    device.pci.is_some_and(|range| range.reaches_all_memory)
}

type Facts = [(&'static str, String); 5];

pub(crate) struct LoadQuestion {
    pub title: String,
    pub facts: Facts,
    pub text: String,
    /// What a person should know about this PC before the yes.
    pub risk: Option<&'static str>,
    /// The label of the button.
    pub yes: &'static str,
}

/// With the version that the person has, if there is one.
fn facts(offer: &ListedDriver, ids: String, old: Option<u32>, device: Option<&UsbDevice>) -> Facts {
    let tested = match &offer.tested {
        Some(version) => {
            let version = plain(version);
            format!("A person used it with this device and EvolOS {version}.")
        }
        None => "Nobody has confirmed yet that it works.".into(),
    };
    let (name, version) = (plain(&offer.name), offer.version);
    let driver = match old {
        Some(old) => format!("{name}, version {version}. You have version {old}."),
        None => format!("{name}, version {version}"),
    };
    // All that goes through a network card goes through its driver.
    let is_card = device.is_some_and(UsbDevice::is_network_card);
    let rights = match (is_card, old.is_some()) {
        (true, true) => "This network card, as before. It cannot reach your files.",
        (true, false) => {
            "This network card, which then connects this PC. It cannot reach your files."
        }
        (false, true) => "This device, as before. It cannot reach your files or the network.",
        (false, false) => "This device. It cannot reach your files or the network.",
    };
    [
        ("Device", ids),
        ("Driver", driver),
        ("Published by", plain(&offer.publisher)),
        ("May use", rights.into()),
        ("Tested", tested),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Section,
        drivers::tests::{READER, SIZE, actions},
    };
    use evolos_actions::Layout;
    use evolos_elements::font::Fonts;
    use evolos_protocol::{Bus, Key, PciRange, TriedDevice, keys};

    const SMALL: (i32, i32) = (320, 200);

    fn offer(needs_newer: bool) -> ListedDriver {
        ListedDriver {
            name: "reader".into(),
            version: 2,
            publisher: "EvolOS".into(),
            bus: READER.bus,
            vendor: READER.vendor,
            product: READER.product,
            bytes: 900,
            tested: None,
            needs_newer,
        }
    }

    /// With a reader and another device.
    fn with(search: Search, offers: &[ListedDriver]) -> Setup {
        let mut view = Setup::default();
        view.open(Section::Hardware);
        for product in [1, 2] {
            view.unused(Some(UsbDevice {
                place: [1, product as u8].into(),
                vendor: 8,
                product,
                name: "Reader".into(),
                ..UsbDevice::default()
            }));
        }
        view.all_arrived();
        view.show_listed(search, offers.into());
        view
    }

    fn begins_with(view: &mut Setup, expected: &[Action]) {
        for size in [SIZE, SMALL] {
            let actions = actions(view, size);
            assert!(actions.starts_with(expected), "{size:?} {actions:?}");
        }
    }

    #[test]
    fn a_device_offers_the_list_next_to_building() {
        use Action::{Build, LoadDriver, LookForDriver};
        let both = [LookForDriver(0), Build(0), LookForDriver(1), Build(1)];
        let found = [LoadDriver(0), Build(0), LookForDriver(1), Build(1)];
        let problem = DriverProblem::Offline;
        for (search, offers, expected) in [
            (Search::Impossible, &[][..], &[Build(0), Build(1)][..]),
            (Search::Ready, &[], &both),
            (Search::Looking, &[], &both),
            (Search::Failed(problem), &[], &both),
            (Search::Done, &[], &both),
            (Search::Done, &[offer(false)], &found),
            (Search::NotLoaded(READER, problem), &[offer(false)], &found),
            (Search::Looking, &[offer(false)], &found),
            (
                Search::Done,
                &[offer(true)],
                &[Build(0), LookForDriver(1), Build(1)],
            ),
            (
                Search::Loading(READER),
                &[offer(false)],
                &[Build(0), Build(1)],
            ),
            (
                Search::Loading(DeviceIds::usb(8, 2)),
                &[offer(false)],
                &[Build(0)],
            ),
        ] {
            begins_with(&mut with(search, offers), expected);
        }
    }

    /// What the AI does with the name of a device is what its buttons do.
    #[test]
    fn a_driver_is_loaded_by_the_name_of_its_device() {
        use crate::DriverWish::Load;
        let button = |search, offers: &[ListedDriver], state| {
            let mut view = with(search, offers);
            view.show_drivers(Vec::new(), [state, None].into());
            view.driver_button(READER, Load)
        };
        let (none, found, newer) = (&[][..], &[offer(false)][..], &[offer(true)][..]);
        let running = Some(DriverState::Running);
        for (search, offers, state, expected) in [
            (Search::Ready, none, None, Ok(Action::LookForDriver(0))),
            (Search::Done, none, None, Ok(Action::LookForDriver(0))),
            (Search::Done, found, None, Ok(Action::LoadDriver(0))),
            (Search::Impossible, none, None, Err("no list")),
            (Search::Loading(READER), found, None, Err("")),
            (Search::Done, newer, None, Err("newer version of EvolOS")),
            (Search::Done, none, running, Err("no newer one")),
            (
                Search::Done,
                found,
                Some(DriverState::OnTrial),
                Err("being tried"),
            ),
        ] {
            match (button(search, offers, state), expected) {
                (Ok(action), Ok(expected)) => assert_eq!(action, expected),
                (Err(why), Err(part)) => assert!(why.contains(part), "{why}"),
                (it, expected) => panic!("{it:?} instead of {expected:?}"),
            }
        }
    }

    #[test]
    fn every_problem_is_said_at_the_device() {
        for problem in [
            DriverProblem::Offline,
            DriverProblem::Unreachable,
            DriverProblem::Clock,
            DriverProblem::Signature,
            DriverProblem::Unusable,
            DriverProblem::Older,
            DriverProblem::WrongFile,
            DriverProblem::Busy,
            DriverProblem::NoList,
        ] {
            let text = |search, offers: &[ListedDriver], ids| {
                with(search, offers).drivers.listed.at_device(0, ids).text
            };
            let why = Some(why(problem));
            assert_eq!(text(Search::Failed(problem), &[], READER), why);
            let not_loaded = Search::NotLoaded(READER, problem);
            assert_eq!(text(not_loaded, &[offer(false)], READER), why);
            assert_eq!(
                text(not_loaded, &[offer(false)], DeviceIds::usb(8, 2)),
                None
            );
        }
    }

    #[test]
    fn a_device_inside_the_pc_says_what_its_driver_can_reach() {
        const NETWORK: u32 = 0x02_0000;
        let ids = DeviceIds::pci(READER.vendor, READER.product);
        let question = |class, reaches_all_memory, old| {
            let mut view = Setup::default();
            view.open(Section::Hardware);
            view.unused(Some(UsbDevice {
                place: [0, 1, 8].into(),
                vendor: ids.vendor,
                product: ids.product,
                classes: [class].into(),
                pci: Some(PciRange {
                    reaches_all_memory,
                    ..PciRange::default()
                }),
                ..UsbDevice::default()
            }));
            view.all_arrived();
            let offer = ListedDriver {
                bus: Bus::Pci,
                ..offer(false)
            };
            view.show_listed(Search::Done, [offer].into());
            if old {
                let mut kept = kept(Some(1));
                kept.device.bus = Bus::Pci;
                view.show_drivers([kept].into(), [Some(DriverState::Running)].into());
            }
            begins_with(&mut view, &[Action::LoadDriver(0)]);
            view.act(Action::LoadDriver(0));
            begins_with(&mut view, &[Action::Agree, Action::Cancel]);
            let question = view.load_question(ids).unwrap();
            (question.facts[3].1.clone(), question.risk)
        };
        let (rights, risk) = question(0x04_0300, false, false);
        assert!(rights.ends_with("your files or the network."));
        assert_eq!(risk, None);
        let (rights, risk) = question(NETWORK, true, false);
        assert!(rights.starts_with("This network card, which then connects this PC."));
        assert_eq!(risk, Some(RISK));
        assert!(question(NETWORK, true, true).0.contains("as before"));
    }

    #[test]
    fn a_driver_is_loaded_only_after_a_yes() {
        let mut view = with(Search::Done, &[offer(false)]);
        view.act(Action::LoadDriver(1));
        assert_eq!(view.question, None, "there is none for it");
        let enter = |view: &mut Setup| {
            let key = Key {
                usage: keys::ENTER,
                ..Key::default()
            };
            view.key(&mut Fonts::new(), key, Layout::Us)
                .into_iter()
                .for_each(|action| view.act(action));
        };
        view.act(Action::LoadDriver(0));
        begins_with(&mut view, &[Action::Agree, Action::Cancel]);
        enter(&mut view);
        assert_eq!(view.question, None);
        assert_eq!(view.take_agreed(), None);

        view.act(Action::LoadDriver(0));
        begins_with(&mut view, &[Action::Agree, Action::Cancel]);
        view.move_focus(false);
        enter(&mut view);
        assert_eq!(view.question, None);
        assert_eq!(view.take_agreed(), Some(offer(false)));
        assert_eq!(view.take_agreed(), None);
    }

    #[test]
    fn the_question_closes_with_its_offer() {
        let mut view = with(Search::Done, &[offer(false)]);
        view.act(Action::LoadDriver(0));
        view.show_listed(Search::Looking, [offer(false)].into());
        assert!(view.question.is_some());
        view.show_listed(Search::Done, Vec::new());
        assert_eq!(view.question, None);
        view.show_listed(Search::Done, [offer(true)].into());
        view.act(Action::LoadDriver(0));
        assert_eq!(view.question, None, "it could not run");
    }

    #[test]
    fn whoever_looked_can_load_at_once() {
        let mut view = with(Search::Looking, &[]);
        view.focus = Some(Action::LookForDriver(0));
        actions(&mut view, SIZE);
        view.show_listed(Search::Done, [offer(false)].into());
        actions(&mut view, SIZE);
        assert_eq!(view.focus, Some(Action::LoadDriver(0)));
    }

    #[test]
    fn the_question_says_who_tested_it() {
        let mut offer = offer(false);
        let tested = |offer: &ListedDriver| facts(offer, String::new(), None, None)[4].1.clone();
        assert_eq!(tested(&offer), "Nobody has confirmed yet that it works.");
        offer.tested = Some("0.1.0".into());
        assert!(tested(&offer).ends_with("EvolOS 0.1.0."));
    }

    fn kept(version: Option<u32>) -> KeptDriver {
        KeptDriver {
            is_camera: false,
            device: TriedDevice {
                bus: Bus::Usb,
                vendor: 8,
                product: 1,
                name: "Reader".into(),
                works: true,
                evolos: String::new(),
            },
            origin: version.map(|version| Origin {
                publisher: "EvolOS".into(),
                version,
            }),
            note: None,
            share: None,
        }
    }

    #[test]
    fn a_kept_driver_from_the_list_is_no_own_one() {
        let mut view = with(Search::Done, &[offer(false)]);
        let running = [Some(DriverState::Running), None];
        view.show_drivers([kept(Some(2))].into(), running.into());
        let remove = Action::RemoveDriver(READER);
        begins_with(&mut view, &[Action::Build(0), remove]);
        assert!(view.remove_driver_text(READER).1.contains("load it again"));
        let noted = view.drivers.kept[0].with_note("Your driver runs.".into());
        assert_eq!(noted, "Your driver runs. It is version 2 from EvolOS.");
        view.show_drivers([kept(None)].into(), running.into());
        assert!(
            view.remove_driver_text(READER)
                .1
                .contains("build a new one")
        );
    }

    fn with_older(search: Search, offers: &[ListedDriver], state: DriverState) -> Setup {
        let mut view = with(search, offers);
        view.show_drivers([kept(Some(1))].into(), [Some(state), None].into());
        view
    }

    #[test]
    fn a_newer_version_is_offered_at_its_device() {
        use Action::{Build, LoadDriver, RemoveDriver, StartAgain};
        use DriverState::{Failed, OnTrial, Running, Waiting};
        let (load, remove) = (LoadDriver(0), RemoveDriver(READER));
        let offered = [load, Build(0), remove];
        let alone = [Build(0), remove];
        let problem = DriverProblem::Offline;
        for (search, state, expected) in [
            (Search::Done, Running, &offered[..]),
            (Search::Looking, Running, &offered),
            (Search::NotLoaded(READER, problem), Running, &offered),
            (Search::WentBack(READER), Running, &offered),
            (Search::Done, Failed, &[load, StartAgain(0), Build(0)]),
            (Search::Done, OnTrial, &alone),
            (Search::Done, Waiting, &alone),
            (Search::Impossible, Running, &alone),
            (Search::Loading(READER), Running, &alone),
            (Search::Trying(READER), Running, &alone),
            (Search::Trying(DeviceIds::usb(8, 2)), Running, &alone),
        ] {
            begins_with(&mut with_older(search, &[offer(false)], state), expected);
        }
        begins_with(
            &mut with_older(Search::Done, &[offer(true)], Running),
            &alone,
        );
        let mut other = offer(false);
        other.publisher = "Somebody".into();
        for (listed, version) in [
            (offer(false), None),
            (offer(false), Some(2)),
            (offer(false), Some(3)),
            (other, Some(1)),
        ] {
            let mut view = with(Search::Done, &[listed]);
            view.show_drivers([kept(version)].into(), [Some(Running), None].into());
            begins_with(&mut view, &alone);
            view.act(load);
            assert_eq!(view.question, None);
        }
    }

    #[test]
    fn the_card_says_how_the_new_version_does() {
        let text = |search| {
            let view = with_older(search, &[offer(false)], DriverState::Running);
            match view
                .drivers
                .listed
                .at_kept(0, &view.drivers.kept[0], DriverState::Running)
            {
                Some(AtKept::Instead(text) | AtKept::Also(text, _)) => text,
                None => String::new(),
            }
        };
        assert_eq!(text(Search::Done), "The list of EvolOS has version 2.");
        assert_eq!(text(Search::Loading(READER)), "EvolOS loads version 2.");
        assert!(text(Search::Trying(READER)).starts_with("Version 2 starts."));
        let back = "Version 2 did not keep running, so version 1 is back.";
        assert_eq!(text(Search::WentBack(READER)), back);
        let problem = DriverProblem::WrongFile;
        assert_eq!(text(Search::NotLoaded(READER, problem)), why(problem));
    }

    #[test]
    fn a_newer_version_needs_a_yes_too() {
        let mut view = with_older(Search::Done, &[offer(false)], DriverState::Running);
        for (moves, agreed) in [(false, None), (true, Some(offer(false)))] {
            view.act(Action::LoadDriver(0));
            begins_with(&mut view, &[Action::Agree, Action::Cancel]);
            if moves {
                view.move_focus(false);
            }
            let key = Key {
                usage: keys::ENTER,
                ..Key::default()
            };
            if let Some(action) = view.key(&mut Fonts::new(), key, Layout::Us) {
                view.act(action);
            }
            assert_eq!(view.question, None);
            assert_eq!(view.take_agreed(), agreed);
        }
        let facts = facts(&offer(false), "0008:0001".into(), Some(1), None);
        assert_eq!(facts[1].1, "reader, version 2. You have version 1.");
        assert!(facts[3].1.starts_with("This device, as before."));

        view.act(Action::LoadDriver(0));
        assert!(view.question.is_some());
        view.show_drivers([kept(Some(2))].into(), [].into());
        assert_eq!(view.question, None, "the person has it now");
    }
}
