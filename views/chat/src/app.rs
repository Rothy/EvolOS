//! What the user sees and does, without drawing it.

mod actions;
mod conversation;
pub mod input;
mod menu_key;
#[cfg(test)]
pub(crate) mod tests;

use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::time::Duration;
use evolos_actions::Call;
use evolos_analysis_view::Analysis;
use evolos_protocol::{
    AnalysisRequest, AutomationRequest, CellInfo, CellState, DevicesRequest, End, FetchEvent,
    FetchRequest, FromManager, InstallEvent, LibraryEvent, ModelRequest, OwnFilesRequest,
    PlayerRequest, Server, SettingsEvent, SharingRequest, Speed, SystemPart, TasksRequest,
    ToManager, UsbDevice, ViewsRequest, WebRequest, WorkshopRequest,
};

use evolos_automation_view::{Action as ThingChange, Automation, net::Step};
use evolos_devices_view::{Action as DeviceChange, Devices};
use evolos_elements::{
    editor::Editor,
    flow::{Scroll, Stop},
    font::Fonts,
    layout::Page,
    paint::Rect,
};
use evolos_player_view::Player;
use evolos_setup::{Action as Change, Effect as Request, Section, Setup};
use evolos_tasks_view::Tasks;
use evolos_workshop_view::Workshop;

use crate::{
    afar::Afar,
    arriving::{Act, Arriving},
    automation::Asked,
    card::Seen,
    devices::Ordered,
    devices::wifi::WifiOfDevices,
    drivers::Drivers,
    hands::{Deed, Hands},
    hosted::{Order, Places},
    kept::Views,
    kiosk::Kiosk,
    line::Line,
    listed::ListedDrivers,
    made::{Built, Open, Origin},
    remote::Remote,
    scene::Seen as SceneSeen,
    share::Sharing,
    shelf::Shelf,
    shown::Shown,
    things::Named,
    unlock::Unlock,
    upcycling::{Lookup, helper::Helpers},
    web::Web,
    workshop::Errand,
};

pub const STARTERS: [&str; 3] = [
    "Explain what an operating system does",
    "Give me three ideas for a rainy afternoon",
    "Write a short poem about the night sky",
];

/// More would not fit into the memory of the model anyway.
const MAX_LETTERS: usize = 6000;

/// The cell that installs EvolOS on a disk.
const INSTALLER: &str = "install";

const CANNOT_SAVE: &str =
    "EvolOS cannot save anything now. Your settings last until you switch this PC off.";

/// Below this share of free room, in percent, the user should know.
const LITTLE_ROOM: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Send,
    Stop,
    /// Opens the question whether to forget this one.
    NewChat,
    ForgetChat,
    /// Does this without asking again.
    Run(Call),
    /// Opens the question whether to switch off.
    Power,
    Cancel,
    Starter(usize),
    Latest,
    ToggleCells,
    ClosePanel,
    SelectCell(usize),
    EndCell(usize),
    /// Opens Setup.
    Open(Section),
    /// The same from a card. The focus knows a button by its action, and the
    /// header has one for the models already.
    OpenModels,
    /// Leads to the field for the passphrase of the keys.
    OpenKeys,
    CheckNetwork,
    /// Shows what happens when this program crashes.
    Crash,
    /// Puts the cursor where the pointer is.
    Write,
    /// Covers what lies below.
    Nothing,
    /// The next message is a wish for a view, or no longer.
    Build,
    /// Opens the view of this message.
    OpenView(usize),
    /// Asks again for the last view.
    TryAgain,
    /// The model builds the last view by itself instead of choosing one.
    BuildAnyway,
    BackToChat,
    /// The next message says what should change in the open view, or no longer.
    OpenChange,
    /// The model corrects what went wrong in the open view.
    RepairView,
    /// Opens the conversation at the open view, or closes it.
    ToggleLine,
    /// Gives the open view the whole screen, or no longer.
    ToggleFull,
    /// Sends the last wish for a view as an ordinary question.
    AnswerInstead,
    /// Opens a view of the menu.
    OpenKept(u32),
    /// Opens a view of the rooms, which Automation keeps.
    OpenRooms(u32),
    /// What belongs to EvolOS is in the menu too.
    OpenChat,
    OpenDevices,
    OpenAutomation,
    /// Opens the page of Automation that says how it is now, room by room.
    OpenNow,
    /// Opens the page of Automation with all things, which is behind the net.
    OpenThings,
    /// Leads from an alert to its card.
    ShowAlert,
    /// The person has seen the alert.
    SeeAlert,
    OpenTasks,
    OpenMusic,
    /// Opens the view for old devices, where it was left.
    OpenUpcycling,
    /// Opens the menu with the views, for the keyboard.
    ShowViews,
    /// Opens the question whether to share the view of this message.
    ShareView(usize),
    /// Takes one of several views into the question, or out of it.
    ChooseOffer(usize),
    /// Shows what one of several views consists of.
    ShowOffer(usize),
    /// Takes a part of a view, or leaves it out.
    ChoosePart(usize, usize),
    /// Shows every letter of a part.
    ShowPart(usize, usize),
    BackToOffers,
    Share,
    /// Agrees to the servers that the question names, or to what Automation wants.
    Agree,
    /// Opens the view again that failed or stopped.
    OpenAgain,
    /// Opens the page where the last address leads to.
    FollowMove,
    PreviousPage,
    /// Opens the question about the servers that a page also uses.
    AskForFiles,
    /// Lets the open page run its scripts, or no longer.
    ToggleScripts,
    /// Lets the open page keep cookies, or forgets them.
    ToggleCookies,
    /// Shows the screen of another computer in real size, or all of it.
    ToggleRealSize,
    /// Another computer has to ask here again before it sees this screen.
    AskHere,
    /// No other computer sees this screen any more.
    AllowNothing,
    /// On the card for a device that was plugged in.
    Device(Act),
}

/// What fills the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Chat,
    Setup,
    Devices,
    Automation,
    Tasks,
    /// The music on a stick.
    Music,
    Workshop,
    /// Gives an old device a second life.
    Analysis,
    Made(Origin),
}

/// Asked on a card above everything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    Power,
    NewChat,
    /// Whether to do this.
    Call(Call),
    /// Whether to share what the model built.
    Share,
    /// Shows the code for GitHub.
    SignIn,
    /// Whether to load a web page or more of its files.
    Sites,
    /// Whether Automation may switch something.
    Automation,
    /// Whether to switch a whole group in which something can do harm.
    Group,
    /// Whether another manager of the unit may do something here.
    Remote,
    /// Whether one that was stopped may still come back by itself.
    Stopped,
    /// Whether to use a device that was plugged in.
    Device,
    /// Whether to install this part of EvolOS, because a person wants what it does.
    Part(SystemPart),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Model(ModelRequest),
    Setup(Request),
    Manager(ToManager),
    Sharing(SharingRequest),
    Views(ViewsRequest),
    Devices(DevicesRequest),
    Automation(AutomationRequest),
    Tasks(TasksRequest),
    Workshop(WorkshopRequest),
    Analysis(AnalysisRequest),
    OwnFiles(OwnFilesRequest),
    Player(PlayerRequest),
    /// Starts a driver that the person keeps, in the cell with this number.
    Run {
        number: u8,
        place: Vec<u8>,
        program: String,
    },
    /// The user agreed to try this driver with the USB device at this place.
    Try {
        place: Vec<u8>,
        program: String,
    },
    Crash,
    Cells(Order),
    /// For the connection with this number.
    Web(usize, WebRequest),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    User,
    Model,
    /// The system itself.
    Notice,
}

pub struct Message {
    pub author: Author,
    pub text: String,
    /// Who wrote it, if that is worth a word.
    pub(crate) writer: Option<String>,
    /// Set when the answer is over.
    pub result: Option<(End, Speed)>,
    /// The text on lines, for a certain width.
    pub(crate) page: Option<(i32, Page)>,
    /// The text describes a view and is not for reading.
    pub(crate) view: Option<Built>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Model {
    /// Its cell does not run or has not said anything yet.
    Away,
    Loading(u8),
    /// Forgets the last conversation.
    Clearing,
    Ready,
    Reading {
        done: u32,
        total: u32,
    },
    Writing,
    Unavailable(String),
}

pub struct App {
    pub fonts: Fonts,
    pub(crate) size: (i32, i32),
    pub(crate) keyboard: Option<bool>,
    pub(crate) cells: Vec<CellInfo>,
    pub(crate) view: View,
    /// Where Setup leads back to.
    pub(crate) before_setup: View,
    /// Counts only while the menu is open.
    pub(crate) before_menu: Option<menu_key::Before>,
    pub setup: Setup,
    /// Comes before every view.
    pub(crate) unlock: Unlock,
    /// Where the devices lead back to.
    pub(crate) before_devices: View,
    /// What Setup leads back to after the workshop, which it opened.
    pub(crate) before_workshop: View,
    pub(crate) devices: Devices,
    /// Where the automation leads back to.
    pub(crate) before_automation: View,
    pub(crate) automation: Automation,
    pub(crate) asked_by_automation: Asked,
    /// What was plugged in and waits for a person.
    pub(crate) arriving: Arriving,
    pub(crate) wifi_of_devices: WifiOfDevices,
    /// What other managers of the unit want here.
    pub(crate) remote: Remote,
    /// Who sees this screen from another computer.
    pub(crate) shown_to: Shown,
    /// Of whoever operates this computer from there.
    pub(crate) hands: Hands,
    /// Which other screen this computer shows.
    pub(crate) afar: Afar,
    pub(crate) scene_seen: SceneSeen,
    /// Where the tasks lead back to.
    pub(crate) before_tasks: View,
    pub(crate) tasks: Tasks,
    /// Where the music leads back to.
    pub(crate) before_music: View,
    pub(crate) player: Player,
    pub(crate) workshop: Workshop,
    pub(crate) drivers: Drivers,
    /// The one that the person opened last.
    pub(crate) camera: Option<UsbDevice>,
    pub(crate) listed: ListedDrivers,
    pub(crate) errand: Errand,
    pub(crate) analysis: Analysis,
    pub(crate) lookup: Lookup,
    pub(crate) helpers: Helpers,
    /// Orders for devices without an answer yet.
    pub(crate) ordered: Vec<Ordered>,
    /// Counts the orders.
    pub(crate) orders: u32,
    /// The message that tells what became of the next order, with the question.
    pub(crate) answers_order: Option<(usize, String)>,
    /// What a model wrote for the dialog that its call opens.
    pub(crate) proposal: Option<String>,
    /// Setup had its chance to open by itself.
    was_welcomed: bool,
    /// All that was saved is here.
    pub(crate) has_settings: bool,
    pub(crate) now: Duration,

    pub(crate) messages: Vec<Message>,
    /// The views that keep their values. What the user sees is at the end.
    pub(crate) open: Vec<Open>,
    pub(crate) places: Places,
    #[cfg(test)]
    pub(crate) guests: crate::hosted::guests::Guests,
    pub(crate) web: Web,
    pub(crate) kept: Views,
    pub(crate) shelf: Shelf,
    pub(crate) kiosk: Kiosk,
    pub(crate) sharing: Sharing,
    pub(crate) line: Line,
    pub(crate) editor: Editor,
    /// The next message is a wish for a view.
    pub(crate) builds: bool,
    pub(crate) model: Model,
    /// Of the one on this PC.
    pub(crate) model_name: String,
    /// Free room in this conversation, in percent.
    pub(crate) left: u8,
    pub(crate) chat: u32,
    /// The model was connected and has not said yet what it knows.
    first_ready: bool,
    restored: bool,
    /// The next part of history continues the last message.
    history_open: bool,
    /// What the user asked last. Decides what the answer may cause.
    pub(crate) asked: String,
    /// The model read something for it that neither the user nor EvolOS wrote.
    has_read_foreign: bool,
    /// What the model does not know yet: the last order and what came of it.
    pub(crate) did: Option<String>,
    /// The song or the model that the next step is about, see `things`.
    pub(crate) named: Option<Named>,
    /// What a model is doing in an open view.
    pub(crate) steps: Option<crate::line::Steps>,
    /// The user wants an answer to it and no tool.
    in_words: bool,

    /// The cell with its details, while the cells are shown beside the chat.
    pub(crate) shown: Option<usize>,
    pub(crate) question: Option<Question>,
    /// What a person wanted that needs a part of EvolOS which is not installed.
    pub(crate) wanted_part: Option<Action>,
    /// The model wants what the open question is about, and not the person.
    pub(crate) model_wants: bool,
    /// Of a card that opened by itself.
    pub(crate) card_seen: Seen,
    /// Cells of a new version wait to take over, the chat among them or not.
    may_replace: Option<bool>,
    /// What the last command did, and whether it is a warning.
    pub(crate) hint: Option<(String, bool)>,
    /// The user sent the text in the field before the model was ready.
    pub(crate) sends_when_ready: bool,
    /// `None` is the text field of the chat, or the inside of another view.
    pub(crate) focus: Option<Action>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    pub(crate) pointer: (i32, i32),
    button: bool,
    /// The button went down in the open view, which hears of the pointer until it
    /// is up again.
    is_in_view: bool,
    /// The card that was open when the button went down.
    began_on: Option<Question>,
    /// Nothing happens any more until the button is up.
    is_spent: bool,
    /// See [`App::set_late`].
    pub(crate) late: Duration,
    /// The card in the last picture, to which `hits` belongs.
    pub(crate) drawn_question: Option<Question>,
    pub(crate) hits: Vec<(Rect, Action)>,
    pub(crate) stops: Vec<Stop<Action>>,

    pub(crate) scroll: Scroll,
    /// Of the cells at the right.
    pub(crate) panel_scroll: Scroll,
    /// Of the views at the left.
    pub(crate) menu_scroll: Scroll,

    pub(crate) effects: Vec<Effect>,
    /// See [`App::when_at_work`].
    pub(crate) at_work: Box<dyn Fn()>,
}

impl Default for App {
    fn default() -> Self {
        App::new()
    }
}

impl App {
    /// At the start of the PC. If there are keys, it first asks for their
    /// passphrase.
    pub fn at_start() -> Self {
        App {
            unlock: Unlock::waiting(),
            ..App::new()
        }
    }

    pub fn new() -> Self {
        App {
            fonts: Fonts::new(),
            size: (0, 0),
            keyboard: None,
            cells: Vec::new(),
            view: View::default(),
            before_setup: View::default(),
            before_menu: None,
            setup: Setup::default(),
            unlock: Unlock::default(),
            before_devices: View::default(),
            before_workshop: View::default(),
            devices: Devices::default(),
            before_automation: View::default(),
            automation: Automation::default(),
            asked_by_automation: Asked::default(),
            arriving: Arriving::default(),
            wifi_of_devices: WifiOfDevices::default(),
            remote: Remote::default(),
            shown_to: Shown::default(),
            hands: Hands::default(),
            afar: Afar::default(),
            scene_seen: SceneSeen::default(),
            before_tasks: View::default(),
            tasks: Tasks::default(),
            before_music: View::default(),
            player: Player::default(),
            workshop: Workshop::default(),
            analysis: Analysis::default(),
            lookup: Lookup::default(),
            helpers: Helpers::default(),
            drivers: Drivers::default(),
            camera: None,
            listed: ListedDrivers::default(),
            errand: Errand::default(),
            ordered: Vec::new(),
            orders: 0,
            answers_order: None,
            proposal: None,
            was_welcomed: false,
            has_settings: false,
            now: Duration::ZERO,
            messages: Vec::new(),
            open: Vec::new(),
            places: Places::default(),
            #[cfg(test)]
            guests: Default::default(),
            web: Web::default(),
            kept: Views::default(),
            shelf: Shelf::default(),
            kiosk: Kiosk::default(),
            sharing: Sharing::default(),
            line: Line::default(),
            editor: Editor::new(MAX_LETTERS),
            builds: false,
            model: Model::Away,
            model_name: String::new(),
            left: 100,
            chat: 0,
            first_ready: false,
            may_replace: None,
            restored: false,
            history_open: false,
            asked: String::new(),
            has_read_foreign: false,
            did: None,
            named: None,
            steps: None,
            in_words: false,
            shown: None,
            question: None,
            wanted_part: None,
            model_wants: false,
            card_seen: Seen::No,
            hint: None,
            sends_when_ready: false,
            focus: None,
            hover: None,
            pressed: None,
            pointer: (-1, -1),
            button: false,
            is_in_view: false,
            began_on: None,
            is_spent: false,
            late: Duration::ZERO,
            drawn_question: None,
            hits: Vec::new(),
            stops: Vec::new(),
            scroll: Scroll {
                follows: true,
                ..Scroll::default()
            },
            panel_scroll: Scroll::default(),
            menu_scroll: Scroll::default(),
            effects: Vec::new(),
            at_work: Box::new(|| {}),
        }
    }

    /// Calls this again and again while something takes so long that this program
    /// could look as if it hung.
    pub fn when_at_work(&mut self, call: impl Fn() + 'static) {
        self.at_work = Box::new(call);
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        self.load_for_pages();
        self.orders_for_views();
        self.ask_for_screen();
        self.tell_state();
        #[cfg(test)]
        self.run_guests();
        self.orders_of_analysis();
        self.use_helper();
        let mut effects = self.effects_of_workshop();
        // Some of them change the volume.
        let of_player = self.orders_of_player();
        effects.extend(of_player);
        let of_setup = self.setup.take_effects();
        if of_setup.iter().any(|it| matches!(it, Request::Fetch(_))) {
            self.shelf.displaced();
        }
        for effect in &of_setup {
            if let Request::Part(part, false) = effect {
                self.leave_part(*part);
            }
        }
        effects.extend(of_setup.into_iter().map(Effect::Setup));
        self.devices.set_shown(self.view == View::Devices);
        let of_devices = self.devices.take_effects();
        effects.extend(of_devices.into_iter().map(Effect::Devices));
        for effect in &effects {
            if let Effect::Devices(DevicesRequest::Switch {
                device, function, ..
            }) = effect
            {
                self.wants_alone(device, function);
            }
        }
        self.tell_zone();
        let of_automation = self.automation.take_effects();
        effects.extend(of_automation.into_iter().map(Effect::Automation));
        effects.extend(self.tasks.take_effects().into_iter().map(Effect::Tasks));
        if effects.is_empty()
            && self
                .may_replace
                .is_some_and(|chat| self.loses_nothing(chat))
        {
            self.may_replace = None;
            effects.push(Effect::Manager(ToManager::Replace));
        }
        effects
    }

    /// If the network starts again, and with it perhaps this program.
    fn loses_nothing(&self, chat: bool) -> bool {
        let is_busy = self.is_answering()
            || self.is_on_errand()
            || self.sends_when_ready
            || !self.ordered.is_empty()
            || self.automation.is_waiting()
            || self.setup.loads_models()
            || self.is_sending()
            || self.is_restarting()
            || self.arriving.is_busy()
            || self.devices.wifi_question().is_some()
            || self.is_afar()
            || self.is_shown_to_others();
        // A new chat would not ask for the passphrase again.
        !is_busy && !(chat && (self.is_used() || self.unlock.is_open() || self.player.plays()))
    }

    /// Has to come before `view`, with the steady clock.
    pub fn tick(&mut self, now: Duration) {
        self.now = now;
        self.follow_keys();
        self.follow_kiosk();
        self.setup.clock.tick(now);
        self.devices.tick(now);
        self.devices.set_clock(self.setup.clock);
        self.automation.tick(now);
        self.automation.set_clock(self.setup.clock.on_the_wall());
        self.end_old_groups();
        self.restart_in_time();
        self.follow_arrival();
        self.open_waiting_card();
        self.watch_click();
        self.check_newer();
        self.tick_views();
        self.analysis.tick(now, self.view == View::Analysis);
        self.watch_screens();
    }

    /// Until something changes by itself.
    pub fn rest(&self) -> Option<Duration> {
        // The lists say how long ago something was.
        let is_list = self.view == View::Devices;
        let has_times = is_list || self.view == View::Automation;
        // A wish without an answer ends after a while, also behind another view.
        let has_times = has_times || self.automation.is_waiting() || self.automation.may_alert();
        let of_devices = has_times.then_some(Duration::from_secs(30));
        let rests = [
            self.setup.clock.rest(),
            self.rest_of_cells(),
            self.rest_of_steps(),
            self.rest_of_building(),
            self.rest_of_newer(),
            self.unlock.rest(self.now),
            self.rest_of_kiosk(),
            self.rest_of_restart(),
            self.rest_of_groups(),
            self.rest_of_screens(),
            self.rest_of_arrival(),
            is_list.then(|| self.devices.rest()).flatten(),
            self.analysis.rest(self.now),
            of_devices,
        ];
        rests.into_iter().flatten().min()
    }

    /// Somebody has a keyboard, here or at the computer from which they operate this one.
    pub(crate) fn can_write(&self) -> bool {
        self.keyboard != Some(false) || self.is_operated()
    }

    /// The line below the text field, and whether it is a warning.
    pub fn status(&self) -> (String, bool) {
        let failed = self.cells.iter().find(|cell| {
            let is_needed = match cell.name.as_str() {
                "picker" => true,
                "model" => self.setup.models.writer.is_none(),
                "keys" => self.setup.models.waits_for_key().is_some(),
                _ => false,
            };
            is_needed && cell.state == CellState::Failed
        });
        if let Some(hint) = &self.hint {
            hint.clone()
        } else if !self.can_write() {
            ("Connect a USB keyboard to write.".into(), true)
        } else if let Some(cell) = failed {
            let name = &cell.name;
            let text = "Open the cells at the top left to start it.";
            (format!("The {name} cell has failed. {text}"), true)
        } else if matches!(self.model, Model::Unavailable(_)) && self.view == View::Automation {
            // A warning beside a sentence that has just worked would look like a failure.
            (crate::automation::WITHOUT_MODEL.into(), false)
        } else if let Model::Unavailable(reason) = &self.model {
            (format!("There is no model: {reason}."), true)
        } else if self.errand.is_asked {
            ("The model works for the workshop.".into(), false)
        } else if self.lookup.is_asked {
            ("The model works on your old device.".into(), false)
        } else if self.is_full() {
            ("This chat is full. Start a new one.".into(), true)
        } else if self.left < LITTLE_ROOM {
            let text = "This chat is almost full. The model will soon need a new one.";
            (text.into(), true)
        } else {
            let text = match (&self.model, &self.setup.models.writer) {
                (Model::Away, _) => "The model is starting.".into(),
                (Model::Loading(percent), _) => {
                    format!("The model is loading, {percent} percent.")
                }
                (_, None) => "The model runs on this PC.".into(),
                (_, Some(model)) => {
                    let clouds = self.setup.models.clouds();
                    let clouds = clouds.map(|names| format!("over the internet to {names}"));
                    let home = match model.server {
                        Server::Computer(server) => {
                            Some(format!("to {} in your network", server.ip()))
                        }
                        Server::Cloud(_) => None,
                    };
                    let what = if self.has_line() {
                        "What you write and this view go"
                    } else {
                        "What you write goes"
                    };
                    match (home, clouds) {
                        (Some(home), Some(clouds)) => format!("{what} {home}, or {clouds}."),
                        (Some(way), None) => format!("{what} {way}."),
                        (None, clouds) => {
                            let way = clouds.unwrap_or_default();
                            format!("{what} {way}, encrypted.")
                        }
                    }
                }
            };
            (text, false)
        }
    }

    pub fn fetcher_connected(&mut self) {
        self.setup.fetcher_connected();
        self.shelf.fetcher_connected();
    }

    pub fn fetcher_lost(&mut self) {
        self.setup.fetcher_lost();
        self.shelf.fetcher_lost();
    }

    pub fn fetched(&mut self, event: FetchEvent) {
        let (is_newer, request) = self.shelf.fetched(&event);
        self.fetch(request);
        self.setup.fetched(event);
        if is_newer {
            self.choose_again();
        }
    }

    pub(crate) fn fetch(&mut self, request: Option<FetchRequest>) {
        let request = request.map(|request| Effect::Setup(Request::Fetch(request)));
        self.effects.extend(request);
    }

    pub fn library(&mut self, event: LibraryEvent) {
        self.setup.library(event);
    }

    pub fn manager(&mut self, message: FromManager) {
        match message {
            FromManager::Computer(computer) => self.setup.computer = computer,
            FromManager::Cell { index, cell } => {
                let index = usize::from(index);
                self.driver_cell(&cell.name, cell.state);
                if cell.name == INSTALLER {
                    self.installation(|setup| setup.installer(cell.state));
                }
                if index < self.cells.len() {
                    self.cells[index] = cell;
                } else if index == self.cells.len() {
                    self.cells.push(cell);
                }
            }
            FromManager::Hardware { text, last } => {
                self.setup.hardware(&text, last);
                if last {
                    let report = self.setup.report().unwrap_or_default();
                    self.analysis.set_hardware(report);
                }
            }
            FromManager::Unused(device) => self.setup.unused(device),
            FromManager::AllUnused => {
                self.devices_without_driver();
                self.look_by_itself();
            }
            FromManager::Driver(news) => self.driver_news(news),
            FromManager::PartSize { part, bytes } => self.setup.part_size(part, bytes),
            FromManager::MayReplace { chat } => self.may_replace = Some(chat),
            _ => {}
        }
    }

    pub fn settings(&mut self, event: SettingsEvent) {
        if let SettingsEvent::KeepsWifi(keeps_wifi) = event {
            self.remote.keeps_wifi = keeps_wifi;
        }
        let is_all = event == SettingsEvent::AllSent;
        let could_save = !self.setup.cannot_save;
        self.setup.settings(event);
        if is_all {
            self.has_settings = true;
            self.welcome();
        }
        // Setup says it by itself.
        if could_save && self.setup.cannot_save && self.view != View::Setup {
            self.hint = Some((CANNOT_SAVE.into(), true));
        }
    }

    pub fn installer(&mut self, event: InstallEvent) {
        self.installation(|setup| setup.install_event(event));
    }

    pub fn installer_lost(&mut self) {
        self.installation(Setup::install_lost);
    }

    /// Setup says it by itself, if it is open.
    fn installation(&mut self, change: impl FnOnce(&mut Setup)) {
        let was_installing = self.setup.is_installing();
        change(&mut self.setup);
        if was_installing && !self.setup.is_installing() && self.view != View::Setup {
            let is_installed = self.setup.is_installed();
            let text = if is_installed {
                "EvolOS is installed. Take out the stick, then restart."
            } else {
                "EvolOS is not installed. Setup says why."
            };
            self.hint = Some((text.into(), !is_installed));
        }
    }

    /// Opens Setup at the first start, unless the user already does something.
    fn welcome(&mut self) {
        if core::mem::replace(&mut self.was_welcomed, true) {
            return;
        }
        let was_restarted = self
            .cells
            .iter()
            .any(|cell| cell.name == "chat" && cell.restarts > 0);
        if !self.setup.is_finished && !was_restarted && !self.is_used() {
            self.open_setup(Section::Keyboard);
        }
    }

    /// The user is doing something here.
    pub(crate) fn is_used(&self) -> bool {
        !self.editor.letters().is_empty()
            || !self.messages.is_empty()
            || !self.open.is_empty()
            || self.question.is_some()
            || self.shown.is_some()
            || self.builds
            || self.view != View::Chat
    }

    pub(crate) fn open(&mut self, section: Section) {
        self.open_setup(section);
    }

    fn open_setup(&mut self, section: Section) {
        // Setup keeps its place if it shows this already.
        if self.view != View::Setup || self.setup.section() != section {
            self.setup.open(section);
        }
        self.show(View::Setup);
    }

    pub(crate) fn show(&mut self, view: View) {
        // Something can still lead back to it.
        let view = match self.is_view_missing(view) {
            true => View::Chat,
            false => view,
        };
        // Nothing leads back to a camera or another screen, which only a person opens.
        let before = match self.view {
            View::Made(Origin::Camera) => View::Chat,
            View::Made(Origin::Remote(_)) => View::Devices,
            before => before,
        };
        if !matches!(view, View::Made(Origin::Remote(_))) {
            self.leave_screens();
        }
        if view != View::Made(Origin::Camera) {
            self.close_camera();
        }
        if view == View::Setup && self.view != View::Setup {
            self.before_setup = before;
        }
        if view == View::Devices && before != View::Devices {
            // Setup could lead back here, and then nothing would lead out.
            self.before_devices = match before {
                View::Made(_) | View::Automation => before,
                _ => View::Chat,
            };
        }
        if view == View::Automation && self.view != View::Automation {
            self.before_automation = match before {
                View::Made(_) => before,
                _ => View::Chat,
            };
        }
        if view == View::Tasks && self.view != View::Tasks {
            // None of these leads back here.
            self.before_tasks = match before {
                View::Made(_) | View::Devices | View::Automation => before,
                _ => View::Chat,
            };
        }
        if view == View::Music && self.view != View::Music {
            self.before_music = match before {
                View::Made(_) => before,
                _ => View::Chat,
            };
        }
        if self.line.changes && core::mem::take(&mut self.sends_when_ready) {
            // Elsewhere, the text would become a question.
            self.hint = None;
        }
        if self.view == View::Automation && view != View::Automation {
            self.automation.look_away();
        }
        self.view = view;
        self.settle_line();
        if let Some(open) = self.open.last_mut() {
            match view {
                View::Made(_) => open.content.begin(),
                _ => open.content.leave(),
            }
        }
        self.shown = None;
        self.focus = None;
        self.hover = None;
        self.pressed = None;
        if self.is_at_hardware() {
            self.look_by_itself();
        }
    }

    pub(crate) fn is_at_hardware(&self) -> bool {
        self.view == View::Setup && self.setup.section() == Section::Hardware
    }

    /// Leads back to a view that was open before. That one still leads to where it
    /// came from.
    pub(crate) fn lead_back(&mut self, view: View) {
        let before = (
            self.before_devices,
            self.before_automation,
            self.before_tasks,
            self.before_music,
        );
        self.show(view);
        (
            self.before_devices,
            self.before_automation,
            self.before_tasks,
            self.before_music,
        ) = before;
    }

    /// Does what the user chose in Setup.
    pub fn change(&mut self, change: Change) {
        match change {
            Change::Run(call) => self.request(call, true),
            Change::Build(index) => {
                if let Some(device) = self.setup.without_driver(index).cloned() {
                    self.open_workshop(device);
                }
            }
            Change::OpenCamera(index) => {
                if let Some(camera) = self.setup.without_driver(index).cloned() {
                    self.open_camera(camera);
                }
            }
            Change::StartAgain(index) => self.start_driver_again(index),
            Change::LookForDriver(_) => self.look_for_driver(),
            Change::Finish | Change::Close => {
                self.setup.act(change);
                self.lead_back(self.before_setup);
            }
            Change::Open(section) => {
                self.setup.act(change);
                if section == Section::Hardware {
                    self.look_by_itself();
                }
            }
            _ => self.setup.act(change),
        }
        if let Some(ids) = self.setup.take_removed() {
            self.remove_driver(ids);
        }
        if let Some(driver) = self.setup.take_agreed() {
            self.load_driver(driver);
        }
        if let Some(ids) = self.setup.take_shared() {
            self.share_driver(ids);
        }
    }

    /// Does what the user chose in the view of the devices.
    pub fn change_device(&mut self, change: DeviceChange) {
        if self.is_too_early_for(change) {
            return;
        }
        self.tell_page_of_networks();
        match change {
            DeviceChange::Close => self.lead_back(self.before_devices),
            DeviceChange::SeeScreen => self.see_screen(),
            DeviceChange::Operate => self.operate_screen(),
            _ if self.waits_for_a_hand(Deed::Devices(change)) => {}
            // The card asks for less than the dialog of the list.
            DeviceChange::AskPair(port) if self.asks_about_port(port) => {}
            _ => self.devices.act(change),
        }
        self.ask_keys_for_page();
    }

    /// Does what the user chose in the list of things.
    pub fn change_thing(&mut self, change: ThingChange) {
        self.automation.act(change);
        self.end_plan_hint();
        match change {
            ThingChange::Close => self.lead_back(self.before_automation),
            ThingChange::ShowDevices => self.show_devices(""),
            ThingChange::ShowCells => self.act(Action::ToggleCells),
            ThingChange::RunHere => self.run_automation_here(),
            ThingChange::Forget => {
                let request = DevicesRequest::StartAutomationOver;
                self.effects.push(Effect::Devices(request));
            }
            ThingChange::Net(Step::Assign(shown)) => self.assign_view(shown),
            ThingChange::Switch(number, _) => self.wants_thing_alone(number),
            ThingChange::SwitchGroup(group, on) => self.switch_group(group, on),
            ThingChange::Search
            | ThingChange::Choose(..)
            | ThingChange::Change(_)
            | ThingChange::Prove(_)
            | ThingChange::End(_)
            | ThingChange::Quiet(..)
            | ThingChange::AskToForget(_)
            | ThingChange::Group(_)
            | ThingChange::Net(_) => {}
        }
    }

    fn is_at_automation(&self) -> bool {
        self.view == View::Automation && self.question.is_none()
    }

    fn is_at_devices(&self) -> bool {
        self.view == View::Devices && self.question.is_none()
    }

    fn is_in_setup(&self) -> bool {
        self.view == View::Setup && self.question.is_none()
    }
}
