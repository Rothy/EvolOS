//! The desktop. It has no access to hardware, only channels to the display,
//! the picker of models, the network, Wi-Fi, the fetcher, the storage, the clock, the
//! library of models, the sharing cell, the keys cell, the devices cell, the
//! cell with the things for automations, the tasks, the workshop, the analysis, the
//! installer, the cell for updates, the manager, the loaders of web pages and the cells of the open views.
#![no_std]
#![no_main]

extern crate alloc;

mod cells;

use alloc::{rc::Rc, vec::Vec};
use core::{
    cell::{Cell, RefCell},
    time::Duration,
};
use evolos_cell::{
    Handle,
    api::{Error, Rights},
    log, now, wait,
};
use evolos_chat::{
    app::{App, Effect, input::Moves},
    scene::news,
    turn::Turn,
};
use evolos_elements::paint::{Item, Picture, Rect, damage};
use evolos_protocol::{
    AnalysisEvent, AnalysisRequest, Area, AutomationEvent, AutomationRequest, DevicesEvent,
    DevicesRequest, DriverNews, FetchEvent, FetchRequest, FromManager, InstallEvent, KeysEvent,
    KeysRequest, LibraryEvent, LibraryRequest, Link, MANAGER, MixerRequest, MixerState, ModelEvent,
    ModelRequest, ModelsEvent, ModelsRequest, NetworkRequest, NetworkState, OwnFilesEvent,
    OwnFilesRequest, PlayerRequest, PlayerState, ROUND, Scene, Service, SettingsEvent,
    SettingsRequest, SharingEvent, SharingRequest, TasksEvent, TasksRequest, TimeEvent,
    TimeRequest, ToManager, UpdateRequest, UpdateState, VERSION, ViewsEvent, ViewsRequest,
    WifiEvent, WifiRequest, WindowEvent, WindowRequest, WorkshopEvent, WorkshopRequest,
};
use evolos_setup::Effect as Request;

use cells::Cells;

evolos_cell::main!(main, heap: 48 << 20);

type Model = Link<ModelRequest, ModelEvent>;
type Models = Link<ModelsRequest, ModelsEvent>;
type Network = Link<NetworkRequest, Vec<NetworkState>>;
type Wifi = Link<WifiRequest, WifiEvent>;
type Files = Link<FetchRequest, FetchEvent>;
type Settings = Link<SettingsRequest, SettingsEvent>;
type Clock = Link<TimeRequest, TimeEvent>;
type Library = Link<LibraryRequest, LibraryEvent>;
type Sharing = Link<SharingRequest, SharingEvent>;
type Keys = Link<KeysRequest, KeysEvent>;
type Views = Link<ViewsRequest, ViewsEvent>;
type Devices = Link<DevicesRequest, DevicesEvent>;
type Automation = Link<AutomationRequest, AutomationEvent>;
type Tasks = Link<TasksRequest, TasksEvent>;
type Workshop = Link<WorkshopRequest, WorkshopEvent>;
type Analysis = Link<AnalysisRequest, AnalysisEvent>;
type Updates = Link<UpdateRequest, UpdateState>;
type Sound = Link<MixerRequest, MixerState>;
type OwnFiles = Link<OwnFilesRequest, OwnFilesEvent>;
type Player = Link<PlayerRequest, PlayerState>;
type Installer = Link<(), InstallEvent>;

struct Window {
    link: Link<WindowRequest, WindowEvent>,
    surface: Option<*mut u32>,
    picture: Picture,
    items: Vec<Item>,
    /// What the display knows about the questions in the picture.
    told: Option<Scene>,
    /// The display still copies from the surface.
    busy: bool,
}

struct Chat {
    app: App,
    manager: Link<ToManager, FromManager>,
    /// The last question of the manager that was answered.
    answered: Rc<Cell<u32>>,
    window: Option<Window>,
    moves: Moves,
    /// Everything that a person did before this time has arrived.
    heard: Duration,
    model: Option<Model>,
    models: Option<Models>,
    network: Option<Network>,
    wifi: Option<Wifi>,
    files: Option<Files>,
    settings: Option<Settings>,
    clock: Option<Clock>,
    library: Option<Library>,
    sharing: Option<Sharing>,
    keys: Option<Keys>,
    views: Option<Views>,
    devices: Option<Devices>,
    automation: Option<Automation>,
    tasks: Option<Tasks>,
    workshop: Option<Workshop>,
    analysis: Option<Analysis>,
    updates: Option<Updates>,
    sound: Option<Sound>,
    own_files: Option<OwnFiles>,
    player: Option<Player>,
    installer: Option<Installer>,
    cells: Cells,
}

fn main() {
    let mut chat = Chat {
        app: App::at_start(),
        manager: Link::new(Handle::given(MANAGER)),
        answered: Rc::default(),
        window: None,
        moves: Moves::default(),
        heard: Duration::ZERO,
        model: None,
        models: None,
        network: None,
        wifi: None,
        files: None,
        settings: None,
        clock: None,
        library: None,
        sharing: None,
        keys: None,
        views: None,
        devices: None,
        automation: None,
        tasks: None,
        workshop: None,
        analysis: None,
        updates: None,
        sound: None,
        own_files: None,
        player: None,
        installer: None,
        cells: Cells::default(),
    };
    chat.app.when_at_work(chat.sign());
    loop {
        // Events count from now on, not from before the sleep.
        chat.app.tick(now());
        chat.serve_manager();
        chat.serve_window();
        chat.serve_model();
        chat.serve_models();
        chat.serve_network();
        chat.serve_wifi();
        chat.serve_files();
        chat.serve_settings();
        chat.serve_clock();
        chat.serve_library();
        chat.serve_sharing();
        chat.serve_keys();
        chat.serve_views();
        chat.serve_devices();
        chat.serve_automation();
        chat.serve_tasks();
        chat.serve_workshop();
        chat.serve_analysis();
        chat.serve_updates();
        chat.serve_sound();
        chat.serve_own_files();
        chat.serve_player();
        chat.serve_installer();
        chat.cells.serve(&mut chat.app);
        chat.apply_effects();
        chat.app.tick(now());
        chat.draw();
        // The views hear that their pictures are on the screen.
        chat.apply_effects();
        chat.sleep();
    }
}

impl Chat {
    /// Tells the manager in the middle of long work that this cell does not hang.
    fn sign(&self) -> impl Fn() + 'static {
        const BETWEEN: Duration = Duration::from_secs(1);
        let manager = self.manager.handle().duplicate(Rights::WRITE);
        let manager = manager.expect("a second way to the manager");
        let manager = RefCell::new(Link::<ToManager, FromManager>::new(manager));
        let answered = Rc::clone(&self.answered);
        let last = Cell::new(Duration::ZERO);
        move || {
            if now() >= last.get() + BETWEEN {
                last.set(now());
                // The next one comes soon.
                let alive = ToManager::Alive(answered.get());
                let _ = manager.borrow_mut().send(&alive);
            }
        }
    }

    fn sleep(&mut self) {
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.window.as_ref().map(|window| window.link.handle()));
        handles.extend(self.model.as_ref().map(Link::handle));
        handles.extend(self.models.as_ref().map(Link::handle));
        handles.extend(self.network.as_ref().map(Link::handle));
        handles.extend(self.wifi.as_ref().map(Link::handle));
        handles.extend(self.files.as_ref().map(Link::handle));
        handles.extend(self.settings.as_ref().map(Link::handle));
        handles.extend(self.clock.as_ref().map(Link::handle));
        handles.extend(self.library.as_ref().map(Link::handle));
        handles.extend(self.sharing.as_ref().map(Link::handle));
        handles.extend(self.keys.as_ref().map(Link::handle));
        handles.extend(self.views.as_ref().map(Link::handle));
        handles.extend(self.devices.as_ref().map(Link::handle));
        handles.extend(self.automation.as_ref().map(Link::handle));
        handles.extend(self.tasks.as_ref().map(Link::handle));
        handles.extend(self.workshop.as_ref().map(Link::handle));
        handles.extend(self.analysis.as_ref().map(Link::handle));
        handles.extend(self.updates.as_ref().map(Link::handle));
        handles.extend(self.sound.as_ref().map(Link::handle));
        handles.extend(self.own_files.as_ref().map(Link::handle));
        handles.extend(self.player.as_ref().map(Link::handle));
        handles.extend(self.installer.as_ref().map(Link::handle));
        handles.extend(self.cells.handles(&self.app));
        let behind = self.manager.is_behind()
            || self.model.as_ref().is_some_and(Link::is_behind)
            || self.models.as_ref().is_some_and(Link::is_behind)
            || self.network.as_ref().is_some_and(Link::is_behind)
            || self.wifi.as_ref().is_some_and(Link::is_behind)
            || self.files.as_ref().is_some_and(Link::is_behind)
            || self.settings.as_ref().is_some_and(Link::is_behind)
            || self.clock.as_ref().is_some_and(Link::is_behind)
            || self.library.as_ref().is_some_and(Link::is_behind)
            || self.sharing.as_ref().is_some_and(Link::is_behind)
            || self.keys.as_ref().is_some_and(Link::is_behind)
            || self.views.as_ref().is_some_and(Link::is_behind)
            || self.devices.as_ref().is_some_and(Link::is_behind)
            || self.automation.as_ref().is_some_and(Link::is_behind)
            || self.tasks.as_ref().is_some_and(Link::is_behind)
            || self.workshop.as_ref().is_some_and(Link::is_behind)
            || self.analysis.as_ref().is_some_and(Link::is_behind)
            || self.updates.as_ref().is_some_and(Link::is_behind)
            || self.sound.as_ref().is_some_and(Link::is_behind)
            || self.own_files.as_ref().is_some_and(Link::is_behind)
            || self.player.as_ref().is_some_and(Link::is_behind)
            || self.installer.as_ref().is_some_and(Link::is_behind)
            || self.cells.is_behind();
        let limit = if behind {
            Some(Duration::from_millis(10))
        } else {
            self.app.rest()
        };
        let start = now();
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
        let end = now();
        // A key or a click would have ended the sleep.
        if end - start > Duration::from_millis(1) {
            self.heard = end;
        }
    }

    fn serve_manager(&mut self) {
        for _ in 0..ROUND {
            let Some((message, handle)) = self.manager.receive().expect("the manager is gone")
            else {
                break;
            };
            match (message, handle) {
                (
                    FromManager::Connect {
                        service,
                        version: VERSION,
                    },
                    Some(channel),
                ) => match service {
                    Service::Window => {
                        self.window = Some(Window {
                            link: Link::new(channel),
                            surface: None,
                            picture: Picture::new(0, 0),
                            items: Vec::new(),
                            told: None,
                            busy: false,
                        });
                    }
                    Service::Model => {
                        // A photo is many messages at once.
                        self.model = Some(Link::new_long(channel));
                        self.app.model_connected();
                    }
                    Service::Models => {
                        self.models = Some(Link::new(channel));
                        self.app.setup.models_connected();
                    }
                    Service::Network => {
                        self.network = Some(Link::new(channel));
                        self.app.network_connected();
                    }
                    Service::Wifi => {
                        self.wifi = Some(Link::new(channel));
                        self.app.wifi_lost();
                    }
                    Service::Files => {
                        self.files = Some(Link::new(channel));
                        self.app.fetcher_connected();
                    }
                    Service::Settings => {
                        self.settings = Some(Link::new(channel));
                        self.app.settings_connected();
                    }
                    Service::Time => self.clock = Some(Link::new(channel)),
                    Service::Library => {
                        self.library = Some(Link::new(channel));
                        self.app.setup.library_lost();
                    }
                    Service::Sharing => {
                        self.sharing = Some(Link::new(channel));
                        self.app.sharing_connected();
                    }
                    Service::Keys => {
                        self.keys = Some(Link::new(channel));
                        self.app.keys_lost();
                    }
                    Service::Views => {
                        self.views = Some(Link::new(channel));
                        self.app.views_connected();
                    }
                    Service::Devices => {
                        // One tag for hundreds of devices is as many messages at once.
                        self.devices = Some(Link::new_long(channel));
                        self.app.devices_lost();
                        self.app.devices_connected();
                    }
                    Service::Automation => {
                        self.automation = Some(Link::new(channel));
                        self.app.automation_connected();
                    }
                    Service::Tasks => {
                        self.tasks = Some(Link::new(channel));
                        self.app.tasks_connected();
                    }
                    Service::Workshop => {
                        self.workshop = Some(Link::new(channel));
                        self.app.workshop_lost();
                    }
                    Service::Analysis => {
                        self.analysis = Some(Link::new(channel));
                        self.app.analysis_connected();
                    }
                    Service::Updates => {
                        self.updates = Some(Link::new(channel));
                        self.app.updates_connected();
                    }
                    Service::Mixer => {
                        self.sound = Some(Link::new(channel));
                        self.app.setup.sound_connected();
                    }
                    Service::OwnFiles => {
                        self.own_files = Some(Link::new(channel));
                        self.app.own_files_connected();
                    }
                    Service::Player => {
                        self.player = Some(Link::new(channel));
                        self.app.player_connected();
                    }
                    Service::Install => {
                        self.installer = Some(Link::new(channel));
                        self.app.setup.install_connected();
                    }
                    Service::Web => self.cells.web_connected(&mut self.app, channel),
                    _ => {}
                },
                (FromManager::Check(number), _) => {
                    let alive = ToManager::Alive(number);
                    self.manager.send(&alive).expect("the manager is gone");
                    self.answered.set(number);
                }
                (FromManager::Driver(DriverNews::Loaded { bytes }), Some(memory)) => {
                    // The manager writes there again only for the next wish.
                    let program = evolos_cell::text(&memory).unwrap_or_default();
                    let program = program.get(..bytes as usize).unwrap_or_default();
                    self.app.driver_loaded(program);
                }
                (message, _) => self.app.manager(message),
            }
        }
        self.manager.flush().expect("the manager is gone");
    }

    fn serve_window(&mut self) {
        self.app.set_late(now().saturating_sub(self.heard));
        for _ in 0..ROUND {
            let Some(window) = &mut self.window else {
                break;
            };
            match window.link.receive() {
                Ok(Some((event, memory))) => {
                    window.event(event, memory);
                    if let Some(event) = self.moves.add(event) {
                        self.app.window(event);
                    }
                    self.answer_display();
                }
                Ok(None) => {
                    self.heard = now();
                    break;
                }
                Err(_) => self.window = None,
            }
        }
        if let Some(event) = self.moves.take() {
            self.app.window(event);
        }
        self.answer_display();
    }

    /// Whoever operates this computer from another one waits for it, so it comes before
    /// the picture.
    fn answer_display(&mut self) {
        while let Some(took) = self.app.take_took() {
            if let Some(window) = &mut self.window {
                // Without a display, `serve_window` notices it.
                let _ = window.link.send(&took);
            }
        }
    }

    fn serve_model(&mut self) {
        for _ in 0..ROUND {
            let Some(model) = &mut self.model else {
                return;
            };
            match model.flush().and_then(|()| model.receive()) {
                Ok(Some((event, _))) => self.app.model(event),
                Ok(None) => return,
                Err(_) => {
                    self.model = None;
                    self.app.model_lost();
                }
            }
        }
    }

    fn serve_models(&mut self) {
        for _ in 0..ROUND {
            let Some(models) = &mut self.models else {
                return;
            };
            match models.flush().and_then(|()| models.receive()) {
                Ok(Some((event, _))) => self.app.setup.models(event),
                Ok(None) => return,
                Err(_) => {
                    self.models = None;
                    self.app.setup.models_lost();
                }
            }
        }
    }

    fn serve_network(&mut self) {
        for _ in 0..ROUND {
            let Some(network) = &mut self.network else {
                return;
            };
            match network.flush().and_then(|()| network.receive()) {
                Ok(Some((lines, _))) => self.app.setup.network = lines,
                Ok(None) => return,
                Err(_) => {
                    self.network = None;
                    self.app.setup.network_lost();
                }
            }
        }
    }

    fn serve_files(&mut self) {
        for _ in 0..ROUND {
            let Some(files) = &mut self.files else {
                return;
            };
            match files.flush().and_then(|()| files.receive()) {
                Ok(Some((event, _))) => self.app.fetched(event),
                Ok(None) => return,
                Err(_) => {
                    self.files = None;
                    self.app.fetcher_lost();
                }
            }
        }
    }

    fn serve_settings(&mut self) {
        for _ in 0..ROUND {
            let Some(settings) = &mut self.settings else {
                return;
            };
            match settings.flush().and_then(|()| settings.receive()) {
                Ok(Some((event, _))) => self.app.settings(event),
                Ok(None) => return,
                Err(_) => self.settings = None,
            }
        }
    }

    fn serve_clock(&mut self) {
        for _ in 0..ROUND {
            let Some(clock) = &mut self.clock else {
                return;
            };
            match clock.flush().and_then(|()| clock.receive()) {
                Ok(Some((event, _))) => self.app.setup.clock.event(event),
                Ok(None) => return,
                Err(_) => self.clock = None,
            }
        }
    }

    fn serve_library(&mut self) {
        for _ in 0..ROUND {
            let Some(library) = &mut self.library else {
                return;
            };
            match library.flush().and_then(|()| library.receive()) {
                Ok(Some((event, _))) => self.app.library(event),
                Ok(None) => return,
                Err(_) => {
                    self.library = None;
                    self.app.setup.library_lost();
                }
            }
        }
    }

    fn serve_sharing(&mut self) {
        for _ in 0..ROUND {
            let Some(sharing) = &mut self.sharing else {
                return;
            };
            match sharing.flush().and_then(|()| sharing.receive()) {
                Ok(Some((event, _))) => self.app.sharing(event),
                Ok(None) => return,
                Err(_) => {
                    self.sharing = None;
                    self.app.sharing_lost();
                }
            }
        }
    }

    fn serve_views(&mut self) {
        for _ in 0..ROUND {
            let Some(views) = &mut self.views else {
                return;
            };
            match views.flush().and_then(|()| views.receive()) {
                Ok(Some((event, _))) => self.app.views(event),
                Ok(None) => return,
                Err(_) => {
                    self.views = None;
                    self.app.views_connected();
                }
            }
        }
    }

    fn serve_wifi(&mut self) {
        for _ in 0..ROUND {
            let Some(wifi) = &mut self.wifi else {
                return;
            };
            match wifi.flush().and_then(|()| wifi.receive()) {
                Ok(Some((event, _))) => self.app.wifi(event),
                Ok(None) => return,
                Err(_) => {
                    self.wifi = None;
                    self.app.wifi_lost();
                }
            }
        }
    }

    fn serve_keys(&mut self) {
        for _ in 0..ROUND {
            let Some(keys) = &mut self.keys else {
                return;
            };
            match keys.flush().and_then(|()| keys.receive()) {
                Ok(Some((event, _))) => self.app.keys(event),
                Ok(None) => return,
                Err(_) => {
                    self.keys = None;
                    self.app.keys_lost();
                }
            }
        }
    }

    fn serve_devices(&mut self) {
        let mut turn = Turn::begin(now());
        while turn.goes_on(now()) {
            let Some(devices) = &mut self.devices else {
                return;
            };
            match devices.flush().and_then(|()| devices.receive()) {
                Ok(Some((event, _))) => self.app.device(event),
                Ok(None) => return,
                Err(_) => {
                    self.devices = None;
                    self.app.devices_lost();
                }
            }
        }
    }

    fn serve_automation(&mut self) {
        let mut turn = Turn::begin(now());
        while turn.goes_on(now()) {
            let Some(automation) = &mut self.automation else {
                return;
            };
            match automation.flush().and_then(|()| automation.receive()) {
                Ok(Some((event, _))) => self.app.automation(event),
                Ok(None) => return,
                Err(_) => {
                    self.automation = None;
                    self.app.automation_lost();
                }
            }
        }
    }

    fn serve_tasks(&mut self) {
        let mut turn = Turn::begin(now());
        while turn.goes_on(now()) {
            let Some(tasks) = &mut self.tasks else {
                return;
            };
            match tasks.flush().and_then(|()| tasks.receive()) {
                Ok(Some((event, _))) => self.app.task(event),
                Ok(None) => return,
                Err(_) => {
                    self.tasks = None;
                    self.app.tasks_lost();
                }
            }
        }
    }

    fn serve_workshop(&mut self) {
        for _ in 0..ROUND {
            let Some(workshop) = &mut self.workshop else {
                return;
            };
            match workshop.flush().and_then(|()| workshop.receive()) {
                Ok(Some((event, _))) => self.app.workshop(event),
                Ok(None) => return,
                Err(_) => {
                    self.workshop = None;
                    self.app.workshop_lost();
                }
            }
        }
    }

    fn serve_analysis(&mut self) {
        for _ in 0..ROUND {
            let Some(analysis) = &mut self.analysis else {
                return;
            };
            match analysis.flush().and_then(|()| analysis.receive()) {
                Ok(Some((event, _))) => self.app.analysis(event),
                Ok(None) => return,
                Err(_) => {
                    self.analysis = None;
                    self.app.analysis_lost();
                }
            }
        }
    }

    fn serve_updates(&mut self) {
        for _ in 0..ROUND {
            let Some(updates) = &mut self.updates else {
                return;
            };
            match updates.flush().and_then(|()| updates.receive()) {
                Ok(Some((state, _))) => self.app.updates(state),
                Ok(None) => return,
                Err(_) => {
                    self.updates = None;
                    self.app.updates_lost();
                }
            }
        }
    }

    fn serve_own_files(&mut self) {
        let mut turn = Turn::begin(now());
        while turn.goes_on(now()) {
            let Some(files) = &mut self.own_files else {
                return;
            };
            match files.flush().and_then(|()| files.receive()) {
                Ok(Some((event, _))) => self.app.own_files(event),
                Ok(None) => return,
                Err(_) => {
                    self.own_files = None;
                    self.app.own_files_lost();
                }
            }
        }
    }

    fn serve_player(&mut self) {
        for _ in 0..ROUND {
            let Some(player) = &mut self.player else {
                return;
            };
            match player.flush().and_then(|()| player.receive()) {
                Ok(Some((state, _))) => self.app.player(state),
                Ok(None) => return,
                // A new one comes, and then the view says what happened.
                Err(_) => self.player = None,
            }
        }
    }

    fn serve_sound(&mut self) {
        for _ in 0..ROUND {
            let Some(sound) = &mut self.sound else {
                return;
            };
            match sound.flush().and_then(|()| sound.receive()) {
                Ok(Some((state, _))) => self.app.setup.sound(state),
                Ok(None) => return,
                Err(_) => {
                    self.sound = None;
                    self.app.setup.sound_lost();
                }
            }
        }
    }

    fn serve_installer(&mut self) {
        for _ in 0..ROUND {
            let Some(installer) = &mut self.installer else {
                return;
            };
            match installer.receive() {
                Ok(Some((event, _))) => self.app.installer(event),
                Ok(None) => return,
                Err(_) => {
                    self.installer = None;
                    self.app.installer_lost();
                }
            }
        }
    }

    fn apply_effects(&mut self) {
        for effect in self.app.take_effects() {
            match effect {
                Effect::Manager(request) => {
                    self.manager.send(&request).expect("the manager is gone");
                }
                Effect::Model(request) => {
                    let sent = self.model.as_mut().map(|model| model.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.model = None;
                        self.app.model_lost();
                    }
                }
                Effect::Setup(Request::Models(request)) => {
                    let sent = self.models.as_mut().map(|models| models.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.models = None;
                        self.app.setup.models_lost();
                    }
                }
                Effect::Setup(Request::Network(request)) => {
                    let sent = self.network.as_mut().map(|network| network.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.network = None;
                        self.app.setup.network_lost();
                    }
                }
                Effect::Setup(Request::Fetch(request)) => {
                    let sent = self.files.as_mut().map(|files| files.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.files = None;
                        self.app.fetcher_lost();
                    }
                }
                Effect::Setup(Request::Settings(request)) => {
                    self.settings
                        .take_if(|settings| settings.send(&request).is_err());
                }
                Effect::Setup(Request::Time(request)) => {
                    self.clock.take_if(|clock| clock.send(&request).is_err());
                }
                Effect::Setup(Request::Library(request)) => {
                    let sent = self.library.as_mut().map(|library| library.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.library = None;
                        self.app.setup.library_lost();
                    }
                }
                Effect::Setup(Request::Wifi(request)) => {
                    let sent = self.wifi.as_mut().map(|wifi| wifi.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.wifi = None;
                        self.app.wifi_lost();
                    }
                }
                Effect::Setup(Request::Keys(request)) => {
                    let sent = self.keys.as_mut().map(|keys| keys.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.keys = None;
                        self.app.keys_lost();
                    }
                }
                Effect::Setup(Request::Updates(request)) => {
                    let sent = self.updates.as_mut().map(|updates| updates.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.updates = None;
                        self.app.updates_lost();
                    }
                }
                Effect::Setup(Request::Sound(request)) => {
                    let sent = self.sound.as_mut().map(|sound| sound.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.sound = None;
                        self.app.setup.sound_lost();
                    }
                }
                Effect::Setup(Request::Install(disk)) => {
                    let install = ToManager::Install(disk);
                    self.manager.send(&install).expect("the manager is gone");
                }
                Effect::Setup(Request::Part(part, is_here)) => {
                    let part = ToManager::Part { part, is_here };
                    self.manager.send(&part).expect("the manager is gone");
                }
                Effect::Sharing(request) => {
                    let sent = self.sharing.as_mut().map(|sharing| sharing.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.sharing = None;
                        self.app.sharing_lost();
                    }
                }
                Effect::Views(request) => {
                    self.views.take_if(|views| views.send(&request).is_err());
                }
                Effect::Devices(request) => {
                    let sent = self.devices.as_mut().map(|devices| devices.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.devices = None;
                        self.app.devices_lost();
                    }
                }
                Effect::Automation(request) => {
                    let sent = self
                        .automation
                        .as_mut()
                        .map(|automation| automation.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.automation = None;
                        self.app.automation_lost();
                    }
                }
                Effect::Tasks(request) => {
                    let sent = self.tasks.as_mut().map(|tasks| tasks.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.tasks = None;
                        self.app.tasks_lost();
                    }
                }
                Effect::Workshop(request) => {
                    let sent = self
                        .workshop
                        .as_mut()
                        .map(|workshop| workshop.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.workshop = None;
                        self.app.workshop_lost();
                    }
                }
                Effect::Analysis(request) => {
                    let sent = self
                        .analysis
                        .as_mut()
                        .map(|analysis| analysis.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.analysis = None;
                        self.app.analysis_lost();
                    }
                }
                Effect::OwnFiles(request) => {
                    let sent = self.own_files.as_mut().map(|files| files.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.own_files = None;
                        self.app.own_files_lost();
                    }
                }
                Effect::Player(request) => {
                    self.player.take_if(|player| player.send(&request).is_err());
                }
                Effect::Try { place, program } => match copy(&program) {
                    Ok(memory) => self
                        .manager
                        .give(&ToManager::TryDriver { place }, memory, PASSED_ON)
                        .expect("the manager is gone"),
                    Err(error) => log!("no memory for the driver: {error:?}"),
                },
                Effect::Run {
                    number,
                    place,
                    program,
                } => match copy(&program) {
                    Ok(memory) => self
                        .manager
                        .give(&ToManager::RunDriver { number, place }, memory, PASSED_ON)
                        .expect("the manager is gone"),
                    Err(error) => log!("no memory for a driver: {error:?}"),
                },
                Effect::Cells(order) => {
                    let window = self.window.as_ref();
                    let points = window.map_or(0, |window| window.picture.pixels.len());
                    self.cells
                        .apply(&mut self.app, &mut self.manager, order, points);
                }
                Effect::Web(index, request) => self.cells.load(&mut self.app, index, &request),
                Effect::Crash => panic!("the user asked for a crash"),
            }
        }
    }

    fn draw(&mut self) {
        let Some(window) = &mut self.window else {
            return;
        };
        let Some(surface) = window.surface.filter(|_| !window.busy) else {
            return;
        };
        let items = self.app.view();
        let area = damage(&window.items, &items).intersection(window.picture.whole());
        let (scene, area) = news(self.app.scene_now(), &mut window.told, area);
        if !area.is_empty() {
            window.picture.paint(&items, area, &mut self.app.fonts);
            window.show(surface, area, scene);
        } else {
            // It is there already.
            self.app.card_is_shown();
        }
        window.items = items;
    }
}

/// The manager gives the program to the cell of the driver.
const PASSED_ON: Rights = Rights::READ.union(Rights::TRANSFER);

/// The text in memory that can be given to a cell.
fn copy(text: &str) -> Result<Handle, Error> {
    let memory = Handle::memory(text.len() as u64)?;
    let place = memory.map(true)?;
    // SAFETY: New memory with room for the text. Nobody else has it yet.
    unsafe { place.copy_from_nonoverlapping(text.as_ptr(), text.len()) }
    Ok(memory)
}

impl Window {
    fn event(&mut self, event: WindowEvent, memory: Option<Handle>) {
        match (event, memory) {
            (WindowEvent::Surface { width, height }, Some(memory)) => {
                let bytes = u64::from(width) * u64::from(height) * 4;
                assert!(memory.size().is_ok_and(|size| size >= bytes));
                let surface = memory.map(true).expect("memory of the window");
                self.surface = Some(surface.cast());
                self.picture = Picture::new(width as i32, height as i32);
                self.items.clear();
                self.busy = false;
                log!("window {width} x {height}");
            }
            (WindowEvent::Shown, _) => self.busy = false,
            _ => {}
        }
    }

    fn show(&mut self, surface: *mut u32, area: Rect, scene: Option<Scene>) {
        for y in area.y..area.bottom() {
            let start = (y * self.picture.width + area.x) as usize;
            let line = &self.picture.pixels[start..start + area.width as usize];
            // SAFETY: The surface is as large as the picture and never unmapped.
            unsafe { surface.add(start).copy_from(line.as_ptr(), line.len()) };
        }
        let area = Area {
            x: area.x as u32,
            y: area.y as u32,
            width: area.width as u32,
            height: area.height as u32,
        };
        // It belongs to the picture that comes right after it.
        if let Some(scene) = scene
            && self.link.send(&WindowRequest::Scene(scene)).is_err()
        {
            self.told = None;
        }
        self.busy = self.link.send(&WindowRequest::Damage(area)).is_ok();
    }
}
