//! Drivers from the signed list. The manager looks for them and checks them, the
//! person agrees, and then EvolOS keeps them like the ones that a person built.

mod newer;

use alloc::{string::String, vec::Vec};
use evolos_driver_files::SharedDriver;
use evolos_protocol::{
    DeviceIds, DriverNews, DriverProblem, DriverWish, ListedDriver, ToManager, TriedDevice,
    UpdateState, UsbDevice,
};
use evolos_setup::{Origin, Search};

use crate::{
    app::{App, Effect},
    drivers::CANNOT_SAVE,
};
use newer::Trial;

#[derive(Default)]
pub(crate) struct ListedDrivers {
    state: State,
    offers: Vec<ListedDriver>,
    arriving: Vec<ListedDriver>,
    /// The devices that were there when it looked last.
    searched: Vec<DeviceIds>,
}

#[derive(Default)]
enum State {
    #[default]
    Ready,
    Looking {
        /// Otherwise a problem is no news for the person.
        is_asked: bool,
    },
    Done,
    Failed(DriverProblem),
    Loading(ListedDriver),
    NotLoaded(ListedDriver, DriverProblem),
    /// Runs instead of an older version, and is not kept yet.
    Trying(Trial),
    WentBack(ListedDriver),
}

impl State {
    fn is_busy(&self) -> bool {
        matches!(
            self,
            State::Looking { .. } | State::Loading(_) | State::Trying(_)
        )
    }
}

impl App {
    pub fn updates(&mut self, state: UpdateState) {
        self.note_update(&state);
        self.setup.updates(state);
        self.look_by_itself();
    }

    pub fn updates_lost(&mut self) {
        self.forget_update();
        self.setup.updates_lost();
        self.show_listed();
    }

    pub(crate) fn look_for_driver(&mut self) {
        match &mut self.listed.state {
            State::Loading(_) | State::Trying(_) => {}
            State::Looking { is_asked } => *is_asked = true,
            _ => self.look(true),
        }
        self.show_listed();
    }

    /// If the person wants EvolOS to look for something new without being asked,
    /// it does so once for each device, as soon as the person opens the hardware.
    pub(crate) fn look_by_itself(&mut self) {
        let mut unused = self.setup.all_unused().iter().map(UsbDevice::ids);
        let is_new = |it: &DeviceIds| !self.listed.searched.contains(it);
        let has_new = unused.any(|it| is_new(&it) && self.kept.driver_for(it).is_none());
        if has_new && matches!(self.listed.state, State::Done) {
            self.listed.state = State::Ready;
        }
        if has_new
            && !self.listed.state.is_busy()
            && self.is_at_hardware()
            && self.setup.looks_by_itself()
            && self.setup.may_get_drivers()
        {
            self.look(false);
        }
        self.show_listed();
    }

    fn look(&mut self, is_asked: bool) {
        self.listed.state = State::Looking { is_asked };
        self.listed.arriving.clear();
        let seen = self.setup.last_driver_list();
        self.wish(DriverWish::Find { seen });
    }

    fn wish(&mut self, wish: DriverWish) {
        self.effects.push(Effect::Manager(ToManager::Driver(wish)));
    }

    pub(crate) fn load_driver(&mut self, driver: ListedDriver) {
        if matches!(self.listed.state, State::Trying(_)) {
            return;
        }
        if self.listed.state.is_busy() {
            self.listed.state = State::NotLoaded(driver, DriverProblem::Busy);
        } else {
            let (name, version) = (driver.name.clone(), driver.version);
            self.listed.state = State::Loading(driver);
            self.wish(DriverWish::Load { name, version });
        }
        self.show_listed();
    }

    pub(crate) fn driver_news(&mut self, news: DriverNews) {
        let state = &self.listed.state;
        match news {
            DriverNews::Found(driver) => self.listed.arriving.push(driver),
            DriverNews::Checked { number } => {
                self.setup.driver_list_checked(number);
                if matches!(state, State::Looking { .. }) {
                    self.listed.state = State::Done;
                    self.listed.offers = core::mem::take(&mut self.listed.arriving);
                    let unused = self.setup.all_unused().iter();
                    self.listed.searched = unused.map(UsbDevice::ids).collect();
                }
            }
            DriverNews::Failed(problem) => {
                self.listed.state = match core::mem::take(&mut self.listed.state) {
                    State::Looking { is_asked: true } => State::Failed(problem),
                    State::Looking { is_asked: false } => State::Ready,
                    State::Loading(driver) => State::NotLoaded(driver, problem),
                    other => other,
                };
            }
            // Its program comes with it, see [`App::driver_loaded`].
            DriverNews::Loaded { .. } => {}
        }
        self.show_listed();
    }

    /// The manager says that this program is what the list says.
    pub fn driver_loaded(&mut self, program: &str) {
        let driver = match core::mem::take(&mut self.listed.state) {
            State::Loading(driver) => driver,
            other => {
                self.listed.state = other;
                return;
            }
        };
        self.listed.state = State::Done;
        let wanted = driver.ids();
        let mut unused = self.setup.all_unused().iter();
        let device = unused.find(|it| it.ids() == wanted);
        let name = device.map(|it| it.name.clone()).filter(|it| !it.is_empty());
        let shared = SharedDriver {
            device: TriedDevice {
                bus: driver.bus,
                vendor: driver.vendor,
                product: driver.product,
                name: name.unwrap_or_else(|| driver.name.clone()),
                works: driver.tested.is_some(),
                evolos: driver.tested.clone().unwrap_or_default(),
            },
            documents: String::new(),
            description: String::new(),
            guesses: String::new(),
            program: program.into(),
        };
        let old = self.kept.origin_of(wanted);
        if old.is_some_and(|old| old.is_older_than(&driver)) {
            return self.try_newer(driver, shared);
        }
        // Meanwhile the person can have built one.
        if self.kept.driver_for(wanted).is_none() {
            let origin = Origin {
                publisher: driver.publisher,
                version: driver.version,
            };
            self.keep_listed(shared, origin);
            self.start_drivers();
        }
        self.show_listed();
    }

    fn keep_listed(&mut self, driver: SharedDriver, origin: Origin) {
        self.kept.keep_listed_driver(driver, origin);
        self.save_views();
        if self.kept.cannot_save() {
            self.hint = Some((CANNOT_SAVE.into(), true));
        }
    }

    fn show_listed(&mut self) {
        let search = match &self.listed.state {
            _ if !self.setup.may_get_drivers() => Search::Impossible,
            State::Ready | State::Looking { is_asked: false } => Search::Ready,
            State::Looking { is_asked: true } => Search::Looking,
            State::Done => Search::Done,
            State::Failed(problem) => Search::Failed(*problem),
            State::Loading(driver) => Search::Loading(driver.ids()),
            State::NotLoaded(driver, problem) => Search::NotLoaded(driver.ids(), *problem),
            State::Trying(Trial { offer, .. }) => Search::Trying(offer.ids()),
            State::WentBack(driver) => Search::WentBack(driver.ids()),
        };
        self.setup.show_listed(search, self.listed.offers.clone());
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        app::{
            View,
            tests::{caused, started},
        },
        drivers::tests::{build, device, plug, ready, runs, saved, stop},
        share::tests::shows,
    };
    use evolos_protocol::{
        Bus, FromManager, PciRange, SettingsEvent, SettingsRequest, UpdateMode, UpdateRequest,
        ViewsEvent,
    };
    use evolos_setup::{Action as Change, Effect as Request, Section};

    pub(super) const IDS: DeviceIds = DeviceIds::usb(0x08E6, 1);

    pub(super) fn offer() -> ListedDriver {
        ListedDriver {
            name: "reader".into(),
            version: 2,
            publisher: "EvolOS".into(),
            bus: IDS.bus,
            vendor: IDS.vendor,
            product: IDS.product,
            bytes: 4,
            tested: Some("0.1.0".into()),
            needs_newer: false,
        }
    }

    fn find(seen: u32) -> Effect {
        Effect::Manager(ToManager::Driver(DriverWish::Find { seen }))
    }

    fn load() -> Effect {
        let (name, version) = ("reader".into(), 2);
        Effect::Manager(ToManager::Driver(DriverWish::Load { name, version }))
    }

    pub(super) fn with(mode: UpdateMode) -> (App, UsbDevice) {
        let mut app = ready();
        app.setup.act(Change::Update(mode));
        app.updates(UpdateState::Unknown);
        let reader = device(1, 2);
        plug(&mut app, std::slice::from_ref(&reader));
        app.take_effects();
        (app, reader)
    }

    pub(super) fn news(app: &mut App, news: DriverNews) {
        app.manager(FromManager::Driver(news));
    }

    fn found(app: &mut App) {
        news(app, DriverNews::Found(offer()));
        news(app, DriverNews::Checked { number: 5 });
    }

    /// The person chose the driver, and the manager got the wish.
    pub(super) fn loading() -> (App, UsbDevice) {
        let (mut app, reader) = with(UpdateMode::Manual);
        app.open(Section::Hardware);
        app.change(Change::LookForDriver(0));
        found(&mut app);
        app.take_effects();
        app.change(Change::LoadDriver(0));
        assert_eq!(caused(&mut app), [], "nobody agreed yet");
        app.change(Change::Agree);
        assert_eq!(caused(&mut app), [load()]);
        (app, reader)
    }

    #[test]
    fn a_listed_driver_starts_at_once_and_is_kept() {
        let (mut app, reader) = loading();
        assert!(shows(&mut app, "EvolOS loads the driver"));
        app.driver_loaded("go()");
        let effects = caused(&mut app);
        assert_eq!(runs(&effects), [(0, 2, "go()")]);
        let kept = saved(effects);
        assert_eq!(kept.len(), 1);
        assert!(shows(&mut app, "It is version 2 from EvolOS."));
        assert_eq!(app.driver_button(IDS), None, "everybody has it already");
        app.driver_loaded("again()");
        assert_eq!(caused(&mut app), [], "nobody asked for it");

        // After a restart it needs no network and no list.
        let mut app = started();
        app.views_connected();
        for (place, data) in kept {
            let last = true;
            app.views(ViewsEvent::Content { place, data, last });
        }
        app.views(ViewsEvent::AllSent);
        plug(&mut app, &[reader]);
        assert_eq!(runs(&caused(&mut app)), [(0, 2, "go()")]);
        app.open(Section::Hardware);
        assert!(shows(&mut app, "It is version 2 from EvolOS."));
        assert_eq!(app.driver_button(IDS), None);

        app.change(Change::RemoveDriver(IDS));
        app.change(Change::Agree);
        assert!(caused(&mut app).contains(&stop(0)));
        assert!(app.kept.driver_for(IDS).is_none());
    }

    #[test]
    fn a_device_inside_the_pc_gets_a_driver_from_the_list_too() {
        let (mut app, reader) = with(UpdateMode::Automatic);
        // The same numbers at USB are another device.
        let card = UsbDevice {
            place: [0, 1, 8].into(),
            pci: Some(PciRange::default()),
            ..reader.clone()
        };
        plug(&mut app, std::slice::from_ref(&card));
        app.open(Section::Hardware);
        assert_eq!(caused(&mut app), [find(0)]);
        let offer = ListedDriver {
            bus: Bus::Pci,
            ..offer()
        };
        news(&mut app, DriverNews::Found(offer));
        news(&mut app, DriverNews::Checked { number: 5 });
        app.take_effects();
        app.change(Change::LoadDriver(0));
        app.change(Change::Agree);
        assert_eq!(caused(&mut app), [load()]);
        app.driver_loaded("go()");
        let effects = caused(&mut app);
        let started: Vec<_> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Run { place, program, .. } => Some((place.clone(), program.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(started, [(card.place.clone(), "go()".into())]);
        let kept = app.kept.driver_for(card.ids()).unwrap();
        assert_eq!(kept.device.evolos, "0.1.0", "as the list says");
        assert!(app.kept.driver_for(IDS).is_none());
        assert!(shows(&mut app, "It is version 2 from EvolOS."));
    }

    #[test]
    fn it_looks_by_itself_only_if_the_person_wants_that() {
        for mode in [UpdateMode::Off, UpdateMode::Manual] {
            let (mut app, _) = with(mode);
            app.open(Section::Hardware);
            assert_eq!(caused(&mut app), []);
            app.change(Change::LookForDriver(0));
            assert_eq!(caused(&mut app), [find(0)], "the person asked for it");
            app.change(Change::LookForDriver(0));
            assert_eq!(caused(&mut app), []);
        }
        let (mut app, reader) = with(UpdateMode::Automatic);
        assert_eq!(caused(&mut app), [], "nobody is at the hardware");
        app.open(Section::Hardware);
        assert_eq!(caused(&mut app), [find(0)]);
        found(&mut app);
        assert!(shows(&mut app, "Load driver"));
        app.take_effects();
        app.show(View::Chat);
        app.open(Section::Hardware);
        app.change(Change::Open(Section::Network));
        app.change(Change::Open(Section::Hardware));
        plug(&mut app, std::slice::from_ref(&reader));
        assert_eq!(caused(&mut app), [], "it knows these devices");
        plug(&mut app, &[reader, device(3, 1)]);
        assert_eq!(caused(&mut app), [find(5)]);
    }

    #[test]
    fn a_problem_is_said_only_to_who_asked() {
        let failed = || DriverNews::Failed(DriverProblem::Offline);
        let (mut app, _) = with(UpdateMode::Automatic);
        app.open(Section::Hardware);
        news(&mut app, failed());
        assert!(!shows(&mut app, "not connected to the internet"));
        assert!(shows(&mut app, "Look for a driver"));
        app.change(Change::LookForDriver(0));
        news(&mut app, failed());
        assert!(shows(&mut app, "not connected to the internet"));

        let (mut app, _) = loading();
        news(&mut app, DriverNews::Failed(DriverProblem::WrongFile));
        assert!(shows(&mut app, "The driver is not what the list says"));
        assert!(app.kept.drivers().is_empty());
        app.driver_loaded("go()");
        assert!(app.kept.drivers().is_empty(), "too late");
    }

    #[test]
    fn the_last_number_is_kept_for_the_next_look() {
        let (mut app, _) = with(UpdateMode::Off);
        app.open(Section::Hardware);
        app.change(Change::LookForDriver(0));
        app.take_effects();
        news(&mut app, DriverNews::Checked { number: 7 });
        let (name, value) = ("drivers".into(), "7".into());
        let save = Request::Settings(SettingsRequest::Set { name, value });
        assert!(app.take_effects().contains(&Effect::Setup(save)));

        let (mut app, _) = with(UpdateMode::Off);
        app.settings(SettingsEvent::Value {
            name: "drivers".into(),
            value: "7".into(),
        });
        app.open(Section::Hardware);
        app.change(Change::LookForDriver(0));
        assert!(caused(&mut app).contains(&find(7)));
    }

    #[test]
    fn a_driver_that_the_person_built_meanwhile_stays() {
        let (mut app, reader) = loading();
        build(&mut app, &reader, "own()");
        app.driver_loaded("go()");
        let kept = app.kept.driver_for(IDS).unwrap();
        assert_eq!(kept.program, "own()");
        assert!(!shows(&mut app, "It is version 2 from EvolOS."));
    }

    #[test]
    fn without_a_key_nobody_is_asked() {
        let (mut app, _) = with(UpdateMode::Automatic);
        for is_lost in [false, true] {
            match is_lost {
                false => app.updates(UpdateState::NoKey),
                true => app.updates_lost(),
            }
            app.open(Section::Hardware);
            let effects = app.take_effects();
            assert!(!effects.contains(&find(0)));
            assert!(!shows(&mut app, "Look for a driver"));
            app.show(View::Chat);
        }
        let mode = Effect::Setup(Request::Updates(UpdateRequest::Mode(UpdateMode::Off)));
        app.setup.act(Change::Update(UpdateMode::Off));
        assert_eq!(app.take_effects().first(), Some(&mode));
    }

    #[test]
    fn a_new_device_was_not_searched_for() {
        let (mut app, reader) = with(UpdateMode::Manual);
        app.open(Section::Hardware);
        app.change(Change::LookForDriver(0));
        news(&mut app, DriverNews::Checked { number: 5 });
        assert!(shows(&mut app, "EvolOS found no driver for it yet."));
        plug(&mut app, &[reader, device(3, 1)]);
        assert!(!shows(&mut app, "EvolOS found no driver for it yet."));
    }
}
