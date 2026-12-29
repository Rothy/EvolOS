use super::*;
use crate::{
    Known, OwnModel,
    clock::tests::{CHRISTMAS_EVE, time},
    disks::tests::disk,
    hardware::{OwnDriver, Undriven, tests::REPORT},
    library::tests::{events, offer, three},
    models::tests::{cloud, model},
    network,
    network::tests::online,
};
use alloc::format;
use evolos_actions::Call;
use evolos_elements::font::Fonts;
use evolos_protocol::{
    Cloud, DiskContent, Key, KeyFileFault, LibraryProblem, LibraryRequest, ListProblem, ModelList,
    ModelState, ModelsRequest, SettingsRequest, TimeSource, keys,
};

pub(crate) const SERVER: &str = "192.168.1.30:11434";

pub(crate) const SIZES: [(i32, i32); 6] = [
    (1920, 1080),
    (1024, 768),
    (800, 600),
    (320, 200),
    (1, 1),
    (0, 0),
];

pub(crate) struct Screen {
    pub(crate) setup: Setup,
    pub(crate) fonts: Fonts,
    pub(crate) size: (i32, i32),
    pub(crate) has_model: bool,
}

impl Screen {
    pub(crate) fn new() -> Self {
        let mut setup = Setup::default();
        setup.open(Section::Keyboard);
        let mut screen = Screen {
            setup,
            fonts: Fonts::new(),
            size: (1024, 768),
            has_model: true,
        };
        screen.draw();
        screen
    }

    /// Everything is there: a network, models, disks and the time.
    pub(crate) fn full() -> Self {
        let mut screen = Screen::new();
        let setup = &mut screen.setup;
        setup.network = vec![online()];
        setup.computer.memory_mib = 8000;
        setup.models_connected();
        for event in events(three()) {
            setup.library(event);
        }
        setup.hardware(REPORT, true);
        setup.clock.event(time(CHRISTMAS_EVE, TimeSource::Network));
        for (number, content) in [(1, DiskContent::Windows), (2, DiskContent::Empty)] {
            let disk = disk(number, 500_000_000_000, content);
            setup.settings(SettingsEvent::Disk(disk));
        }
        screen
    }

    pub(crate) fn draw(&mut self) {
        let known = Known {
            cells: &[],
            model: match self.has_model {
                true => OwnModel::Runs("Usual"),
                false => OwnModel::Missing,
            },
            has_keyboard: true,
        };
        self.setup.view(&mut self.fonts, self.size, &known);
    }

    pub(crate) fn open(&mut self, section: Section) {
        self.setup.open(section);
        self.draw();
    }

    pub(crate) fn is_shown(&mut self, action: Action) -> bool {
        self.draw();
        self.setup.stops.iter().any(|stop| stop.action == action)
    }

    pub(crate) fn key(&mut self, key: Key) -> Option<Action> {
        let action = self.setup.key(&mut self.fonts, key);
        self.carry_out(action);
        action
    }

    pub(crate) fn press(&mut self, usage: u8) -> Option<Action> {
        self.key(Key {
            usage,
            ..Key::default()
        })
    }

    /// As the program around does it, without asking first.
    pub(crate) fn carry_out(&mut self, action: Option<Action>) {
        match action {
            Some(Action::Run(call)) => self.setup.run(call),
            Some(action) => self.setup.act(action),
            None => {}
        }
        self.draw();
    }

    /// Scrolls there with the focus, then uses the mouse.
    pub(crate) fn click(&mut self, action: Action) -> Option<Action> {
        self.draw();
        let stop = self.setup.stops.iter().find(|stop| stop.action == action);
        let stop = *stop.unwrap_or_else(|| panic!("{action:?} is not shown"));
        self.setup.show(&stop);
        self.draw();
        let hits = &self.setup.hits;
        let (area, _) = hits.iter().find(|hit| hit.1 == action).unwrap();
        let place = (area.x + area.width / 2, area.y + area.height / 2);
        let mut result = None;
        for button in [false, true, false] {
            result = self.setup.point(&mut self.fonts, place, button);
        }
        self.carry_out(result);
        result
    }

    pub(crate) fn write(&mut self, text: &str) {
        for letter in text.bytes() {
            self.press(match letter {
                b' ' => keys::SPACE,
                letter => keys::A + (letter - b'a'),
            });
        }
    }

    /// Without what is saved.
    pub(crate) fn caused(&mut self) -> Vec<Effect> {
        let mut effects = self.setup.take_effects();
        effects.retain(|effect| !matches!(effect, Effect::Settings(_)));
        effects
    }
}

#[test]
fn a_search_leads_to_the_first_model_in_the_network() {
    let found = |screen: &mut Screen| {
        let model = model(SERVER, "gemma3:4b");
        screen.setup.models(ModelsEvent::Found(model));
        screen.draw();
    };
    let search = || {
        let mut screen = Screen::full();
        screen.size = (1024, 600);
        screen.setup.is_finished = true;
        screen.setup.run(Call::FindModels(None));
        screen.setup.open_search();
        screen.draw();
        screen
    };
    let is_visible = |screen: &Screen, action| {
        let area = screen.setup.scroll.area;
        let hit = screen.setup.hits.iter().find(|hit| hit.1 == action);
        hit.is_some_and(|(place, _)| area.contains((place.x + 1, place.bottom() - 1)))
    };
    let mut screen = search();
    let area = screen.setup.scroll.area;
    let heading = screen.setup.others_at - area.y;
    assert!((0..area.height / 2).contains(&heading), "{heading}");
    found(&mut screen);
    assert_eq!(screen.setup.focus, Some(Action::UseModel(0)));
    assert!(is_visible(&screen, Action::UseModel(0)));

    let mut screen = search();
    screen.press(keys::TAB);
    let focus = screen.setup.focus;
    found(&mut screen);
    assert_eq!(screen.setup.focus, focus, "nothing takes it away");
}

#[test]
fn the_included_model_can_take_over_again() {
    let mut screen = Screen::full();
    screen.open(Section::Model);
    for (id, state) in [
        ("usual", ModelState::OnStick),
        ("large", ModelState::Running),
    ] {
        let id = id.into();
        screen.setup.library(LibraryEvent::State { id, state });
    }
    screen.click(Action::Show(1));
    screen.click(Action::Next(1));
    let id = "usual".into();
    let expected = Effect::Library(LibraryRequest::Use { id });
    assert_eq!(screen.caused(), [expected]);
}

#[test]
fn a_new_list_does_not_change_what_a_click_means() {
    let mut screen = Screen::full();
    screen.open(Section::Model);
    screen.click(Action::Show(2));
    screen.setup.focus = Some(Action::Load(2));
    let mut offers = three();
    offers.reverse();
    events(offers.clone())
        .into_iter()
        .for_each(|event| screen.setup.library(event));
    assert_eq!(screen.press(keys::ENTER), None);
    assert_eq!(screen.setup.shown.as_deref(), Some("large"));
    screen.click(Action::Load(0));
    assert_eq!(screen.setup.question, Some(Question::Load("large".into())));
}

pub(crate) fn allow() -> Effect {
    Effect::Network(NetworkRequest::Allow(SERVER.parse().unwrap()))
}

pub(crate) fn using(names: &[&str]) -> Effect {
    let models = names.iter().map(|name| model(SERVER, name)).collect();
    Effect::Models(ModelsRequest::Use(models))
}

pub(crate) const FIND: Action = Action::Run(Call::FindModels(None));

pub(crate) fn with_models() -> Screen {
    let mut screen = Screen::full();
    screen.open(Section::Model);
    screen.click(FIND);
    assert_eq!(screen.caused(), [Effect::Network(NetworkRequest::Search)]);
    assert!(!screen.is_shown(FIND), "it is already searching");
    for name in ["gemma3:4b", "qwen3:30b"] {
        let found = ModelsEvent::Found(model(SERVER, name));
        screen.setup.models(found);
    }
    screen.setup.models(ModelsEvent::Searched);
    assert!(screen.is_shown(FIND));
    screen
}

pub(crate) const PASSPHRASE: Action = Action::Write(Field::Passphrase);

pub(crate) fn opened(screen: &mut Screen, models: &[RemoteModel], state: KeysState) {
    screen.setup.keys(KeysEvent::Models(models.to_vec()));
    screen.setup.keys(KeysEvent::State(state));
    screen.draw();
}

#[test]
fn closed_keys_take_back_an_open_question() {
    let mut screen = Screen::full();
    screen.open(Section::Model);
    let flash = [cloud(Cloud::Mistral, "flash")];
    opened(&mut screen, &flash, KeysState::Open);
    screen.click(Action::UseModel(0));
    opened(&mut screen, &[], KeysState::Locked);
    assert_eq!(screen.setup.question, None);
    screen.setup.act(Action::Agree);
    assert_eq!(screen.caused(), []);
}

#[test]
fn the_hardware_report_arrives_in_parts() {
    let mut setup = Setup::default();
    let (start, end) = REPORT.split_at(30);
    setup.hardware(start, false);
    assert_eq!((&setup.hardware, setup.missing_drivers()), (&None, None));
    setup.hardware(end, true);
    assert_eq!(setup.hardware.as_deref(), Some(REPORT));
    assert_eq!(setup.missing_drivers(), Some(2));
    setup.settings(SettingsEvent::ReportSaved(true));
    assert!(setup.is_hardware_saved);
    setup.settings_connected();
    assert!(!setup.is_hardware_saved, "the service says it again");
}

#[test]
fn a_device_without_driver_leads_to_its_workshop() {
    let report = "EvolOS hardware report 1\n\
        \nNo driver yet\nSound: Intel, 8086:a348, PCI 00:1f.3\nCard reader: 08e6:4433, USB 1-2\n\
        Card reader: 08e6:4433, USB 1-2.1\n\nWith a driver\nKeyboard: USB 1-3, used as keyboard\n\
        Webcam: Cam, 046d:0826, USB 1-4\n";
    let undriven = |port: &str, own_driver| Undriven {
        port: port.into(),
        own_driver,
    };
    let mut screen = Screen::new();
    screen.setup.hardware(report, true);
    screen.open(Section::Hardware);
    assert!(!screen.is_shown(Action::Driver(0)), "nobody can build one");
    for (own_driver, missing) in [
        (None, 3),
        (Some(OwnDriver::Stands), 3),
        (Some(OwnDriver::Runs), 2),
    ] {
        let devices = [("PCI 00:1f.3", own_driver), ("USB 1-3", None)];
        let devices = devices.map(|(port, own_driver)| undriven(port, own_driver));
        screen.setup.undriven(devices.into());
        assert_eq!(screen.setup.missing_drivers(), Some(missing));
        assert!(!screen.is_shown(Action::Driver(1)), "it has a driver");
        let chosen = screen.click(Action::Driver(0));
        assert_eq!(chosen, Some(Action::Driver(0)));
    }
    screen.setup.undriven(vec![undriven("USB 1-4", None)]);
    let chosen = screen.click(Action::Driver(0));
    assert_eq!(chosen, Some(Action::Driver(0)), "it opens the camera");
    screen.setup.undriven(Vec::new());
    assert!(!screen.is_shown(Action::Driver(0)));
}

#[test]
fn settings_survive_a_restart() {
    let fixed = network::wish(network::EXAMPLE);
    let Some(network::Wish::Use(address)) = fixed else {
        panic!("{fixed:?}");
    };
    let mut screen = with_models();
    screen.click(Action::UseModel(0));
    screen.click(Action::Agree);
    screen.click(Action::UseModel(1));
    let setup = &mut screen.setup;
    setup.run(Call::SetKeyboard(Layout::German));
    setup.run(Call::SetAddress(address));
    setup.set_zone(&ZONES[7]);
    setup.act(Action::Finish);
    setup.take_effects();
    setup.settings_connected();
    let saved = setup.take_effects();

    let mut setup = Setup::default();
    for effect in saved {
        let Effect::Settings(SettingsRequest::Set { name, value }) = effect else {
            continue;
        };
        setup.settings(SettingsEvent::Value { name, value });
    }
    assert_eq!(setup.layout, Layout::German);
    assert_eq!(setup.clock.zone.name, ZONES[7].name);
    assert!(setup.is_finished);
    setup.take_effects();
    setup.network_connected();
    setup.models_connected();
    let set = Effect::Network(NetworkRequest::Set {
        addressing: address,
        card: online().hardware_address,
    });
    let both = using(&["qwen3:30b", "gemma3:4b"]);
    assert_eq!(setup.take_effects(), [set, allow(), both]);

    setup.act(Action::UseThisPc);
    setup.settings(SettingsEvent::Value {
        name: "model.1".into(),
        value: format!("{SERVER} gemma3:4b"),
    });
    assert!(!setup.models.has_chosen(), "the last word counts");
}

#[test]
fn disks_come_and_go() {
    let mut screen = Screen::full();
    assert_eq!(screen.setup.disks.len(), 2);
    for number in [1, 1, 99] {
        screen.setup.settings(SettingsEvent::DiskGone { number });
    }
    assert_eq!(screen.setup.disks.len(), 1);
    screen.open(Section::Place);
    screen.setup.settings_connected();
    assert!(
        screen.setup.disks.is_empty(),
        "the service names them again"
    );
}

pub(crate) fn strange() -> [alloc::string::String; 4] {
    [
        "".into(),
        "unbreakable".repeat(300),
        "\u{0}\n\t\u{202E}\u{1F600} \u{FFFD}".repeat(20),
        "many words ".repeat(400),
    ]
}

#[test]
fn any_message_and_any_screen_is_fine() {
    let mut screen = Screen::full();
    for (number, text) in (0..5000).zip(strange().iter().cycle()) {
        let done = u64::MAX - number;
        let state = match number % 8 {
            0 => ModelState::Loading { done },
            1 => ModelState::Failed(LibraryProblem::NoRoom),
            2 => ModelState::Next,
            3 => ModelState::Running,
            4 => ModelState::Offered,
            5 => ModelState::Waiting { done },
            6 => ModelState::Outdated { bytes: done },
            _ => ModelState::Checking,
        };
        let mut offer = offer(&format!("{number}{text}"), number % 3, u32::MAX, state);
        (offer.about, offer.license) = (text.clone(), text.clone());
        (offer.name, offer.source) = (text.clone(), text.clone());
        let id = offer.id.clone();
        if number % 1000 == 0 {
            let is_new = number % 2000 == 0;
            screen
                .setup
                .library(LibraryEvent::List { count: 24, is_new });
        }
        screen.setup.library(LibraryEvent::Offer(offer));
        screen.setup.library(LibraryEvent::State { id, state });
        let mut disk = disk(number as u32, done, DiskContent::Empty);
        (disk.name, disk.about) = (text.clone(), text.clone());
        screen.setup.settings(SettingsEvent::Disk(disk));
        let name = text.chars().take(200).collect::<alloc::string::String>();
        let found = ModelsEvent::Found(model("10.0.0.1:1", &name));
        screen.setup.models(found);
        let name = text.clone();
        let value = text.clone();
        screen.setup.settings(SettingsEvent::Value { name, value });
    }
    for source in [TimeSource::Network, TimeSource::Computer] {
        for started in [0, u64::MAX] {
            screen.setup.clock.event(time(started, source));
            walk(&mut screen);
        }
    }
    let faults = [
        KeyFileFault::Damaged,
        KeyFileFault::Unsupported,
        KeyFileFault::TooLarge,
        KeyFileFault::TooCostly,
    ];
    let states = [
        KeysState::Unknown,
        KeysState::NoFile,
        KeysState::Locked,
        KeysState::Open,
    ];
    for state in states.into_iter().chain(faults.map(KeysState::Unusable)) {
        for cloud in [Cloud::Mistral, Cloud::Foundry, Cloud::Claude] {
            let status = u16::MAX;
            screen.setup.keys(KeysEvent::Answered { cloud, status });
        }
        opened(&mut screen, &[], state);
        walk(&mut screen);
        let models = strange().map(|name| cloud(Cloud::Claude, &name));
        opened(&mut screen, &models, state);
        walk(&mut screen);
    }
    for list in [
        ModelList::Looking,
        ModelList::Ready,
        ModelList::Failed(ListProblem::Refused),
        ModelList::Failed(ListProblem::Missing),
        ModelList::Failed(ListProblem::Unreachable),
    ] {
        screen.setup.keys(KeysEvent::List(list));
        opened(&mut screen, &[], KeysState::Open);
        walk(&mut screen);
    }
    for text in strange() {
        screen.setup.hardware(&(REPORT.repeat(9) + &text), true);
        walk(&mut screen);
    }
}

pub(crate) fn walk(screen: &mut Screen) {
    for size in SIZES {
        screen.size = size;
        for section in Section::ALL {
            screen.open(section);
            for usage in [keys::RIGHT, keys::TAB, keys::PAGE_DOWN, keys::TAB, keys::UP] {
                screen.press(usage);
            }
            screen.setup.wheel(i32::MIN);
            screen.setup.wheel(i32::MAX);
        }
    }
}
