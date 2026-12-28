//! Drivers from the signed list, offered at a device that has none. The program
//! around the view looks for them and loads them.

use alloc::{format, string::String, vec::Vec};
use evolos_elements::{
    flow::Flow,
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::{DriverProblem, ListedDriver};

use crate::{Action, Devices, drivers::title, state::Question, words::plain};

type Scene<'a> = AnyScene<'a, Action>;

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
    Loading(u16, u16),
    NotLoaded(u16, u16, DriverProblem),
}

#[derive(Default)]
pub(crate) struct Listed {
    search: Search,
    offers: Vec<ListedDriver>,
    agreed: Option<ListedDriver>,
}

impl Listed {
    fn offer(&self, ids: (u16, u16)) -> Option<&ListedDriver> {
        let mut offers = self.offers.iter();
        offers.find(|it| (it.vendor, it.product) == ids)
    }

    /// How it stands for a device without a driver, and what to do about it.
    pub fn at_device<'a>(&self, index: usize, ids: (u16, u16)) -> At<'a> {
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
        let is_loading = matches!(self.search, Search::Loading(..));
        let (text, button) = match (self.search, self.offer(ids)) {
            (Search::Impossible, _) => (None, None),
            (Search::Loading(vendor, product), _) if (vendor, product) == ids => {
                (Some("EvolOS loads the driver for it."), wait)
            }
            (Search::NotLoaded(vendor, product, problem), Some(_)) if (vendor, product) == ids => {
                (Some(why(problem)), load)
            }
            (_, Some(offer)) if offer.needs_newer => (
                Some("There is a driver for it, but it needs a newer version of EvolOS."),
                None,
            ),
            (_, Some(_)) => (
                Some("There is a driver for it in the list of EvolOS."),
                if is_loading { wait } else { load },
            ),
            (Search::Ready | Search::NotLoaded(..), None) => (None, look),
            (Search::Loading(..), None) => (None, None),
            (Search::Looking, None) => (Some("EvolOS looks for a driver for it."), look),
            (Search::Done, None) => (Some("EvolOS found no driver for it yet."), look),
            (Search::Failed(problem), None) => (Some(why(problem)), look),
        };
        At { text, button }
    }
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

impl Devices {
    /// How the search is, and all drivers that it found.
    pub fn show_listed(&mut self, search: Search, offers: Vec<ListedDriver>) {
        self.listed.search = search;
        self.listed.offers = offers;
        if let Some(Question::LoadDriver(vendor, product)) = self.question
            && self.listed.offer((vendor, product)).is_none()
        {
            self.close_dialog();
        }
    }

    /// Whether the list has a driver for these numbers.
    pub fn has_offer(&self, ids: (u16, u16)) -> bool {
        self.listed.offer(ids).is_some()
    }

    /// The driver that the person agreed to load.
    pub fn take_agreed(&mut self) -> Option<ListedDriver> {
        self.listed.agreed.take()
    }

    pub(crate) fn ask_to_load(&mut self, index: usize) {
        if let Some(device) = self.unused.get(index)
            && let ids = (device.vendor, device.product)
            && self.listed.offer(ids).is_some_and(|it| !it.needs_newer)
        {
            self.ask(Question::LoadDriver(ids.0, ids.1));
        }
    }

    pub(crate) fn agree_to_load(&mut self, vendor: u16, product: u16) {
        self.listed.agreed = self.listed.offer((vendor, product)).cloned();
        self.close_dialog();
    }

    pub(crate) fn draw_load(&mut self, scene: &mut Scene, vendor: u16, product: u16) {
        let Some(offer) = self.listed.offer((vendor, product)) else {
            return;
        };
        let is_it = |name: &&str| !name.is_empty();
        let mut devices = self.unused.iter();
        let device = devices.find(|it| (it.vendor, it.product) == (vendor, product));
        let name = device.map(|it| it.name.as_str()).filter(is_it);
        let (name, ids) = title(name.unwrap_or_default(), vendor, product);
        let question = format!("Load the driver for {name}?");
        let facts = facts(offer, ids);
        let mut scroll = core::mem::take(&mut self.dialog);
        scene.dialog(&question, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            let facts = facts
                .each_ref()
                .map(|(name, value)| (*name, value.as_str()));
            flow.add(|at| scene.facts(at, &facts));
            flow.add(|at| {
                let text = "EvolOS keeps it and starts it with the device. You can remove it at \
                            any time.";
                scene.body(at, text)
            });
            flow.add(|at| {
                let buttons = [
                    Button::new(Some(Action::Cancel), "Cancel", Look::Outlined),
                    Button::new(Some(Action::Agree), "Load driver", Look::Strong),
                ];
                scene.buttons(at, &buttons)
            });
            flow.height()
        });
        self.dialog = scroll;
    }
}

fn facts(offer: &ListedDriver, ids: String) -> [(&'static str, String); 5] {
    let tested = match &offer.tested {
        Some(version) => {
            let version = plain(version);
            format!("A person used it with this device and EvolOS {version}.")
        }
        None => "Nobody has confirmed yet that it works.".into(),
    };
    [
        ("Device", ids),
        (
            "Driver",
            format!("{}, version {}", plain(&offer.name), offer.version),
        ),
        ("Published by", plain(&offer.publisher)),
        (
            "May use",
            "This device. It cannot reach your files or the network.".into(),
        ),
        ("Tested", tested),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DriverState, KeptDriver,
        tests::{SIZE, actions},
    };
    use evolos_actions::Layout;
    use evolos_elements::font::Fonts;
    use evolos_protocol::{Key, TriedDevice, UsbDevice, keys};

    const READER: (u16, u16) = (8, 1);
    const SMALL: (i32, i32) = (320, 200);

    fn offer(needs_newer: bool) -> ListedDriver {
        ListedDriver {
            name: "reader".into(),
            version: 2,
            publisher: "EvolOS".into(),
            vendor: READER.0,
            product: READER.1,
            bytes: 900,
            tested: None,
            needs_newer,
        }
    }

    /// With a reader and another device.
    fn with(search: Search, offers: &[ListedDriver]) -> Devices {
        let mut view = Devices::default();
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

    fn begins_with(view: &mut Devices, expected: &[Action]) {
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
            (Search::NotLoaded(8, 1, problem), &[offer(false)], &found),
            (Search::Looking, &[offer(false)], &found),
            (
                Search::Done,
                &[offer(true)],
                &[Build(0), LookForDriver(1), Build(1)],
            ),
            (
                Search::Loading(8, 1),
                &[offer(false)],
                &[Build(0), Build(1)],
            ),
            (Search::Loading(8, 2), &[offer(false)], &[Build(0)]),
        ] {
            begins_with(&mut with(search, offers), expected);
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
                with(search, offers).listed.at_device(0, ids).text
            };
            let why = Some(why(problem));
            assert_eq!(text(Search::Failed(problem), &[], READER), why);
            let not_loaded = Search::NotLoaded(8, 1, problem);
            assert_eq!(text(not_loaded, &[offer(false)], READER), why);
            assert_eq!(text(not_loaded, &[offer(false)], (8, 2)), None);
        }
    }

    #[test]
    fn a_driver_is_loaded_only_after_a_yes() {
        let mut view = with(Search::Done, &[offer(false)]);
        view.act(Action::LoadDriver(1));
        assert_eq!(view.question, None, "there is none for it");
        let enter = |view: &mut Devices| {
            let key = Key {
                usage: keys::ENTER,
                ..Key::default()
            };
            view.key(&mut Fonts::new(), key, Layout::Us)
                .into_iter()
                .for_each(|action| view.act(action));
        };
        view.act(Action::LoadDriver(0));
        begins_with(&mut view, &[Action::Cancel, Action::Agree]);
        enter(&mut view);
        assert_eq!((view.question, view.take_agreed()), (None, None));

        view.act(Action::LoadDriver(0));
        begins_with(&mut view, &[Action::Cancel, Action::Agree]);
        view.move_focus(true);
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
        let tested = |offer: &ListedDriver| facts(offer, String::new())[4].1.clone();
        assert_eq!(tested(&offer), "Nobody has confirmed yet that it works.");
        offer.tested = Some("0.1.0".into());
        assert!(tested(&offer).ends_with("EvolOS 0.1.0."));
    }

    #[test]
    fn a_kept_driver_from_the_list_is_no_own_one() {
        let mut view = with(Search::Done, &[offer(false)]);
        let kept = |publisher| KeptDriver {
            device: TriedDevice {
                vendor: 8,
                product: 1,
                name: "Reader".into(),
                works: true,
            },
            publisher,
            note: None,
            share: None,
        };
        let running = [Some(DriverState::Running), None];
        view.show_drivers([kept(Some("EvolOS".into()))].into(), running.into());
        let remove = Action::RemoveDriver(8, 1);
        begins_with(&mut view, &[Action::Build(0), remove]);
        assert!(view.remove_driver_text(8, 1).1.contains("load it again"));
        let noted = view.kept[0].with_note("Your driver runs.".into());
        assert_eq!(noted, "Your driver runs. It comes from EvolOS.");
        view.show_drivers([kept(None)].into(), running.into());
        assert!(view.remove_driver_text(8, 1).1.contains("build a new one"));
    }
}
