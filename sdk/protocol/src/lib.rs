//! What cells say to each other. Every message is one of the enums below.
//!
//! New variants go to the end, because their position is their number on the
//! wire. Any other change raises [`VERSION`].
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod analysis;
mod automation;
mod blocks;
mod camera;
mod cloud;
mod control;
mod device_wifi;
mod devices;
mod disks;
mod driver;
mod driver_list;
mod frames;
mod groups;
mod hand;
mod hardware;
mod install;
mod internet;
pub mod keys;
mod kiosk;
mod library;
mod link;
mod meeting;
mod model_files;
mod models;
mod moving;
mod nets;
mod own_files;
mod player;
mod purpose;
mod radio;
mod remote;
mod room_view;
mod seed;
mod serial;
mod session;
mod settings;
mod sharing;
mod show;
mod sound;
mod system_parts;
mod tags;
mod tasks;
mod time;
mod units;
mod updates;
mod usb;
mod versions;
mod view;
mod views;
mod web;
mod wifi;
mod wifi_rules;
mod workshop;

use alloc::{string::String, vec::Vec};
use core::net::{Ipv4Addr, SocketAddrV4};
use serde::{Deserialize, Serialize};

pub use analysis::{
    AnalysisEvent, AnalysisRequest, AnalysisState, AnalysisStep, Effort, Finding, MAX_HEARD,
    MAX_PHOTO, MAX_PHOTO_FILE, MAX_PHOTOS, MAX_REMARK, PHOTO_FOLDER, PhotosEvent, PhotosRequest,
    Way,
};
pub use automation::{
    AutomationEvent, AutomationRequest, DevicesState, MAX_SENSORS, MAX_THINGS, Thing,
};
pub use blocks::{BLOCK, BlockEvent, BlockRequest, ChosenDisk, InnerDisk, MANY_BLOCKS};
pub use camera::{
    CameraEvent, CameraMode, CameraProblem, CameraRequest, MAX_MODES, MAX_PICTURE, PictureFormat,
};
pub use cloud::{
    Cloud, CloudEvent, CloudPlace, CloudRequest, KEY_FILE, KeepProblem, Keeping, KeyFileEvent,
    KeyFileFault, KeyFileRequest, KeysEvent, KeysRequest, KeysState, ListProblem, MAX_CLOUD_MODELS,
    MAX_KEY_FILE, MAX_PASSPHRASE, MIN_PASSPHRASE, MISTRAL_SERVER, ModelList, OLD_KEY_FILE,
    has_room, is_cloud, is_project,
};
pub use control::{
    ControlEvent, ControlProblem, ControlRequest, DeviceSensor, DeviceThing, MAX_WISHES, NotKept,
    OLDEST_STATE_FORM, OutputRule, RuleWhen, STATE_FORM, ThingId, ThingKind, owner,
};
pub use device_wifi::{DeviceWifiEvent, DeviceWifiRequest, KnownWifi, PairWifi};
pub use devices::{
    Board, BoardProblem, BoardStep, ChangeProblem, Changing, Contact, DeskState, DeviceDetails,
    DeviceInfo, DeviceKind, DeviceListEvent, DeviceListRequest, DeviceProblem, DeviceSetup,
    DevicesEvent, DevicesRequest, FIRST_RIGHTS, FROM_ANOTHER_PC, FunctionInfo, Harm, Introduction,
    IntroductionInfo, IntroductionState, JoinProblem, Joining, MAX_DEVICES, MAX_FOLDERS, MAX_LOST,
    MAX_MANAGERS, MAX_SAID, MAX_UNIT_NAME, ManagerInfo, Offers, PairingProblem, PairingStep,
    PartInfo, Plugged, PluggedState, Probe, ProbeProblem, Probed, Question, Said, Standing,
    UnitInfo, Update, UpdateWait, Updates, can_change_wifi, firmware_number, unit_name,
};
pub use disks::{DiskContent, DiskInfo};
pub use driver::{Broken, CardLink, Ethernet, InputDriver, NetworkDriver, Started};
pub use driver_list::{DriverNews, DriverProblem, DriverWish, ListedDriver};
pub use frames::{FrameJoin, split_frame};
pub use groups::{
    Group, KnownGroup, MAX_GROUP_NAME, MAX_GROUPS, MAX_MEMBERS, Member, Parts, Tells, in_parts,
};
pub use hand::{Hand, Hands, Missed};
pub use hardware::{
    Bus, DeviceIds, MAX_ABOUT, MAX_CLASSES, MAX_DEVICE_NAME, MAX_PLACE, PciRange, TextJoin,
    UsbDevice, maker, pci_port,
};
pub use install::{InstallEvent, InstallProblem};
pub use internet::{FetchEvent, FetchProblem, FetchRequest, InternetRequest};
pub use kiosk::Shown;
pub use library::{
    LibraryEvent, LibraryProblem, LibraryRequest, MAX_OFFER_ABOUT, MAX_OFFER_ID, MAX_OFFER_TEXT,
    MAX_OFFERS, ModelOffer, ModelState, is_offer_id,
};
pub use link::{Link, ROUND};
pub use meeting::{MAX_MEASURED, Measured, Met};
pub use model_files::{
    ModelFileEvent, ModelFileRequest, ModelFilesEvent, ModelFilesRequest, RunningModel,
    StartProblem, StickModel,
};
pub use models::{
    ConnectionEvent, ConnectionRequest, DeviceConnectionRequest, MAX_CHOSEN, MAX_MODEL_NAME,
    MODEL_PORTS, ModelsEvent, ModelsRequest, RemoteModel, SMALL_MODEL, Server, billions,
};
pub use moving::{
    DeviceWifi, MOVED_PER_MESSAGE, MoveEnd, MoveState, MoveStep, Moving, move_devices,
};
pub use nets::{
    EVERY_DAY, FIRST_NET, Joins, KnownPlan, LONGEST, LastRun, MAX_JOINED, MAX_NET_NAME, MAX_NETS,
    MAX_PLANS, MAX_TOLD, MINUTES_OF_DAY, MOST_FROM_SUN, Net, NetDevice, Plan, PlanDoes, PlanStart,
    PlanState, Senseless, Target, WEEKEND, WORKDAYS,
};
pub use own_files::{
    MAX_ENDING, MAX_ENDINGS, MAX_FILE_NAME, MAX_FOLDER_NAME, MAX_OWN_FILES, OpenFileEvent,
    OpenFileRequest, OwnFile, OwnFilesEvent, OwnFilesRequest,
};
pub use player::{MAX_TITLE, PLAYABLE, PlayerProblem, PlayerRequest, PlayerState, Playing};
pub use purpose::{Limit, Proof, Sensor, Side, Use, Watched};
pub use radio::{MAX_NETWORK_NAME, RadioEvent, RadioKey, RadioKeyKind, RadioRequest, Station};
pub use remote::{
    Choice, LEVEL_OF_HANDS, LEVEL_OF_SCREEN, MAX_CELL_NAME, MAX_VERSION, MOST_FAILED, PcOrder,
    PcSays, PcState, RemoteAnswer, RemoteChoice, RemoteQuestion, RemoteRefusal, RemoteWish, What,
    version_text,
};
pub use room_view::{
    MAX_ROOM_PARTS, MAX_ROOM_VIEW_NAME, MAX_ROOM_VIEWS, MOST_LARGER, RoomPart, RoomView,
};
pub use seed::Seed;
pub use serial::{MAX_SERIAL, MAX_WRITES, SerialEvent, SerialRequest};
pub use session::{
    MAX_LAYOUT, MOST_VISITS, RemoteAway, RemoteEnd, RemoteSecret, RemoteSession, RemoteSide,
    SessionEvent, SessionRequest, SessionStart, VISITS_PER_MESSAGE, Visit,
};
pub use settings::{MAX_SETTING_NAME, MAX_SETTING_VALUE, Saving, SettingsEvent, SettingsRequest};
pub use sharing::{
    DriverPart, MAX_ISSUE, MAX_POST, MAX_POST_WITH_PHOTO, MAX_SHARING, PostEvent, PostPlace,
    PostRequest, SIGN_IN_ADDRESS, SharingEvent, SharingProblem, SharingRequest, SignIn,
    TriedDevice,
};
pub use show::{SIGN_SIZE, Scene, ShowEvent, ShowRequest};
pub use sound::{
    MixerRequest, MixerState, PROGRAM_FRAMES, SOUND_FRAMES, SOUND_RATE, SoundEvent, SoundRequest,
    SpeakerEvent, SpeakerRequest,
};
pub use system_parts::SystemPart;
pub use tags::{ALSO, MAX_TAG, MAX_TAGS, TYPE, Tag, add_tag, read_tags, tags_text};
pub use tasks::{
    MAX_LIVE_TASKS, MAX_PAST_TASKS, MAX_TASK_KEY, MAX_TASK_PARTS, MAX_TASK_STEP, MAX_TASK_TEXT,
    MAX_TASK_THING, MAX_TASK_TITLE, MAX_TASKS, NewTask, Task, TaskEvent, TaskFileEvent,
    TaskFileRequest, TaskKeeping, TaskPart, TaskProblem, TaskRequest, TaskState, TaskTag,
    TasksEvent, TasksRequest,
};
pub use time::{
    MADE, TIME_SERVERS, TimeEvent, TimeRequest, TimeServerEvent, TimeServerRequest, TimeSource,
};
pub use units::{
    Announcement, FIRST_ACCEPTED, PassedEvent, PassedRequest, UNIT_PORT, UnitConnectionEvent,
    UnitConnectionRequest,
};
pub use updates::{
    NewVersion, RunningVersion, UpdateAnswer, UpdateMode, UpdateOrder, UpdateProblem,
    UpdateRequest, UpdateState,
};
pub use usb::{
    LOST, MAX_ENDPOINTS, MAX_TRANSFER, MAX_USB, STREAM_MEMORY, STREAM_PACKET, STREAM_PARTS,
    UsbEndpoint, UsbEvent, UsbKind, UsbProblem, UsbRequest, packets,
};
pub use versions::{PIECE, StoreRequest};
pub use view::{FromView, MAX_LINK_TEXT, MAX_VIEW, MOST_VIEWS, ToView, ViewKind};
pub use views::{ViewsEvent, ViewsRequest};
pub use web::{
    MAX_CONTENT, MAX_CONTENT_KIND, MAX_COOKIES, MAX_KIND, WebEvent, WebRequest, is_in_site, is_site,
};
pub use wifi::{
    ForDevices, MAX_NETWORKS, MAX_WIFI_PASSWORD, NETWORKS_PER_MESSAGE, Safety, WifiEvent, WifiKey,
    WifiKeysEvent, WifiKeysRequest, WifiLogin, WifiNetwork, WifiProblem, WifiRequest, WifiState,
};
pub use wifi_rules::{MAX_WIFI_RULES, WIFI_RULES_PER_MESSAGE, WifiName, WifiRule, wifi_for};
pub use workshop::{
    MAX_SOURCE, MAX_WORDS, Paper, Step, TrialEvent, WorkshopEvent, WorkshopRequest, WorkshopState,
};

pub const VERSION: u32 = 10;

/// Handle of the channel to the manager in every cell. All other rights arrive
/// through it, each with a message that says what it is.
pub const MANAGER: u32 = 1;

/// Longest text in one message. Leaves room for everything around it.
pub const MAX_TEXT: usize = 800;

/// Longest Ethernet frame, without its checksum.
pub const MAX_FRAME: usize = 1514;

/// Most network cards the manager reports.
pub const MAX_CARDS: usize = 100;

/// Most network cards that work at the same time, and most of one driver.
pub const MAX_LINES: usize = 4;

/// Most bytes of [`NetworkState::problem`].
pub const MAX_PROBLEM: usize = 160;

/// What two connected cells talk about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Service {
    /// Drivers send [`InputEvent`] to the display.
    Input,
    /// The display sends [`WindowEvent`], the program answers with [`WindowRequest`].
    Window,
    /// The program sends [`ModelRequest`], the model answers with [`ModelEvent`].
    Model,
    /// The driver of a network card sends [`FrameEvent`], the network answers
    /// with [`FrameRequest`].
    Frames,
    /// The network sends a list of [`NetworkState`], the program answers with
    /// [`NetworkRequest`].
    Network,
    /// Like [`Service::Model`], but always the model on this PC.
    LocalModel,
    /// The program sends [`ModelsRequest`], the picker answers with
    /// [`ModelsEvent`].
    Models,
    /// The program sends [`ConnectionRequest`], the network answers with
    /// [`ConnectionEvent`].
    Connections,
    /// The driver of a disk sends [`BlockEvent`], the storage answers with
    /// [`BlockRequest`].
    Blocks,
    /// The program sends [`SettingsRequest`], the storage answers with
    /// [`SettingsEvent`].
    Settings,
    /// The program sends [`FetchRequest`], the fetcher answers with
    /// [`FetchEvent`].
    Files,
    /// The fetcher sends [`InternetRequest`], the network answers with
    /// [`ConnectionEvent`].
    Internet,
    /// The program sends [`TimeRequest`], the clock answers with
    /// [`TimeEvent`].
    Time,
    /// The clock sends [`TimeServerRequest`], the network answers with
    /// [`TimeServerEvent`].
    TimeServers,
    /// The program sends [`LibraryRequest`], the library answers with
    /// [`LibraryEvent`].
    Library,
    /// The library sends [`ModelFilesRequest`], the storage answers with
    /// [`ModelFilesEvent`].
    ModelFiles,
    /// The program sends [`SharingRequest`], the sharing cell answers with
    /// [`SharingEvent`].
    Sharing,
    /// The sharing cell sends [`PostRequest`], the fetcher answers with
    /// [`PostEvent`].
    Posts,
    /// The program sends [`KeysRequest`], the cell `keys` answers with
    /// [`KeysEvent`].
    Keys,
    /// The storage sends [`KeyFileEvent`], the cell `keys` answers with
    /// [`KeyFileRequest`].
    KeyFile,
    /// The picker sends [`CloudRequest`], the cell `keys` answers with
    /// [`CloudEvent`].
    CloudModels,
    /// The cell `keys` sends [`PostRequest`] for a [`CloudPlace`], the fetcher
    /// answers with [`PostEvent`].
    CloudPosts,
    /// The model cell sends [`ModelFileRequest`], the storage answers with
    /// [`ModelFileEvent`].
    ModelFile,
    /// The program sends [`ViewsRequest`], the storage answers with
    /// [`ViewsEvent`].
    Views,
    /// The program sends [`DevicesRequest`], the cell `devices` answers with
    /// [`DevicesEvent`].
    Devices,
    /// The cell `devices` sends [`DeviceConnectionRequest`], the network answers
    /// with [`ConnectionEvent`].
    DeviceConnections,
    /// The cell `devices` sends [`DeviceListRequest`], the storage answers with
    /// [`DeviceListEvent`].
    DeviceList,
    /// The driver of serial ports sends [`SerialEvent`], the cell `devices`
    /// answers with [`SerialRequest`].
    Serial,
    /// The driver on trial sends [`UsbRequest`], the driver of the USB controller
    /// answers with [`UsbEvent`]. The manager connects them for one try.
    Usb,
    /// The driver on trial sends [`TrialEvent`] to the workshop and expects
    /// nothing. The manager connects them for one try.
    Trial,
    /// The program sends [`WorkshopRequest`], the workshop answers with
    /// [`WorkshopEvent`].
    Workshop,
    /// The cell `devices` sends [`UnitConnectionRequest`], the network answers
    /// with [`UnitConnectionEvent`].
    UnitConnections,
    /// The program sends [`ToView`], the view answers with [`FromView`].
    View,
    /// The program sends [`WebRequest`], the cell `web` answers with
    /// [`WebEvent`].
    Web,
    /// Like [`Service::Internet`], but only for the sites that a person allowed.
    Sites,
    /// The installer sends [`InstallEvent`] to the program and expects nothing.
    Install,
    /// The installer sends [`BlockRequest`], the storage answers with
    /// [`BlockEvent`]. It is only for reading what EvolOS started from.
    StartDisk,
    /// The program sends [`UpdateRequest`], the cell `updates` answers with
    /// [`UpdateState`].
    Updates,
    /// The cell `automate` sends [`ControlRequest`], the cell `devices` answers with
    /// [`ControlEvent`].
    Control,
    /// The program sends [`AutomationRequest`], the cell `automate` answers
    /// with [`AutomationEvent`].
    Automation,
    /// The driver of a camera sends [`CameraEvent`], the view answers with
    /// [`CameraRequest`]. The manager connects them while a person looks.
    Camera,
    /// The cell `wifi` sends [`RadioRequest`], the driver of a Wi-Fi card
    /// answers with [`RadioEvent`].
    Radio,
    /// The program sends [`WifiRequest`], the cell `wifi` answers with
    /// [`WifiEvent`].
    Wifi,
    /// The keys send [`WifiKeysEvent`], the cell `wifi` answers with
    /// [`WifiKeysRequest`].
    WifiKeys,
    /// The program sends [`AnalysisRequest`], the cell `analysis` answers with
    /// [`AnalysisEvent`].
    Analysis,
    /// The cell `analysis` sends [`PhotosRequest`], the storage answers with
    /// [`PhotosEvent`].
    Photos,
    /// The driver of a sound device sends [`SpeakerEvent`], the cell `sound`
    /// answers with [`SpeakerRequest`].
    Speakers,
    /// A program sends [`SoundRequest`], the cell `sound` answers with
    /// [`SoundEvent`].
    Sound,
    /// The program sends [`MixerRequest`], the cell `sound` answers with
    /// [`MixerState`].
    Mixer,
    /// The program sends [`TasksRequest`], the cell `tasks` answers with
    /// [`TasksEvent`].
    Tasks,
    /// This part of EvolOS sends [`TaskRequest`], the cell `tasks` answers with
    /// [`TaskEvent`]. The cell `tasks` knows only from here who has the other end.
    TasksOf(TaskPart),
    /// The cell `tasks` sends [`TaskFileRequest`], the storage answers with
    /// [`TaskFileEvent`].
    TaskFile,
    /// The program sends [`OwnFilesRequest`], the storage answers with
    /// [`OwnFilesEvent`].
    OwnFiles,
    /// The storage sends [`OpenFileEvent`], the player answers with
    /// [`OpenFileRequest`].
    OpenFile,
    /// The program sends [`PlayerRequest`], the player answers with
    /// [`PlayerState`].
    Player,
    /// The small cell of a session sends [`PassedRequest`], the network answers with
    /// [`PassedEvent`]. The manager connects them for one session, with
    /// [`Service::Session`]. The side keeps both apart if this computer has two.
    PassedLine(RemoteSide),
    /// The cell `devices` sends [`SessionRequest`], the small cell of a session
    /// answers with [`SessionEvent`].
    Session(RemoteSide),
    /// The display sends [`ShowEvent`] to the cell `remote`. Whatever comes back does
    /// nothing.
    Show,
    /// The same in place of [`Service::Show`], and here `remote` sends [`ShowRequest`]: a
    /// manager may use mouse and keyboard as well. So only the manager of the cells
    /// decides which of both a session is.
    Operate,
    /// The cell `devices` sends [`DeviceWifiRequest`], the cell `keys` answers with
    /// [`DeviceWifiEvent`]. Nobody else has this channel, because it carries the
    /// passwords of Wi-Fi networks that a person let devices have.
    DeviceWifi,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FromManager {
    /// Comes with a channel. A new one replaces a broken one.
    Connect {
        service: Service,
        version: u32,
    },
    /// Comes with the memory of the screen.
    Screen(Screen),
    /// Comes with the port 0x60.
    KeyboardData,
    /// Comes with the port 0x64.
    KeyboardCommand,
    /// Comes with the registers of a PCI device.
    PciDevice {
        vendor: u16,
        device: u16,
    },
    /// Comes with the authority to create memory for devices, after all devices.
    Dma,
    /// Comes with the memory of the model file. The cores are what the PC has.
    ModelFile {
        bytes: u64,
        cores: u32,
    },
    /// There will be no model file, for this reason.
    NoModelFile(String),
    Computer(Computer),
    Cell {
        index: u8,
        cell: CellInfo,
    },
    /// Comes with memory of a VirtIO device that holds this structure. The
    /// structures of a device follow each other, [`VirtioPart::Common`] first.
    Virtio {
        vendor: u16,
        device: u16,
        part: VirtioPart,
        offset: u32,
    },
    /// All network cards in this PC.
    NetworkCards(Vec<NetworkCard>),
    /// The PC is about to lose its power. Goes to the cells that asked for it
    /// with [`ToManager::NeedsNotice`]. They bring their devices to rest and end.
    SwitchOff,
    /// The place of the saved files, `None` if there is none.
    SavedFiles(Option<SavedFiles>),
    /// A part of the report about all devices. A new report replaces the old
    /// one.
    Hardware {
        text: String,
        last: bool,
    },
    /// When this PC started, by its own clock, in seconds since 1970. The clock
    /// can be wrong.
    Date {
        seconds: u64,
    },
    /// Comes with the place of the saved files, and whenever another one runs.
    RunningModel(RunningModel),
    /// Instead of [`FromManager::ModelFile`]: the storage has the file.
    ModelOnStick {
        cores: u32,
    },
    /// Comes with the text of a driver, after everything it may use.
    Program {
        provides: Vec<Service>,
    },
    /// A USB device without a driver, for those who get the report. `None` comes
    /// before the first one and means that the old ones no longer count.
    Unused(Option<UsbDevice>),
    /// Comes with a channel for [`Service::Usb`]. The device at this place belongs
    /// to whoever has the other end, until that is gone.
    Lend {
        place: Vec<u8>,
    },
    /// Comes after the last [`FromManager::Unused`] of a report.
    AllUnused,
    /// Comes with a channel for [`Service::Blocks`]. Whoever has the other end
    /// may write to this one disk. It is gone for everybody else until then.
    OpenDisk(ChosenDisk),
    /// For the storage.
    Store(StoreRequest),
    /// For the cell `updates`.
    Update(UpdateOrder),
    /// For the chat: a new version waits until the person loses nothing. If the
    /// chat itself is new, that is more.
    MayReplace {
        chat: bool,
    },
    /// For the chat.
    Driver(DriverNews),
    /// Comes before any channel. `None` if only the processor can help.
    Random(Option<Seed>),
    /// Comes with a file from the stick that a device needs, before
    /// [`FromManager::Dma`].
    DeviceFile {
        name: String,
    },
    /// The registers of a PCI device for a program, which gets no others. Comes
    /// with the ports, or with the memory pages that hold them from `start` on.
    LentDevice {
        vendor: u16,
        device: u16,
        range: PciRange,
        start: u16,
    },
    /// Asks a cell without which nobody can use the PC whether it still works. It
    /// answers with [`ToManager::Alive`] and this number.
    Check(u32),
    /// For the cell `wifi`: a restart from far away follows. It answers the cell `keys`
    /// with [`WifiKeysRequest::ForRestart`].
    KeepWifi,
    /// For the storage: whether this version runs for the first time and may still go
    /// back to the one before by itself. Each new storage hears it before
    /// [`FromManager::SavedFiles`], and again as soon as the version stays.
    Trial(bool),
    /// For the cell `devices`: a person here stopped the session. It comes before the
    /// cell `remote` ends. So whoever sees that end finds this message here already.
    RemoteStopped,
    /// For the chat: how large the files of this part are, if somebody can remove it.
    PartSize {
        part: SystemPart,
        bytes: u64,
    },
}

/// How to find the files that EvolOS may write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFiles {
    /// The file with the settings begins with it, on this one stick only.
    pub id: [u8; 16],
    /// First block of the partition with the files.
    pub start: u64,
    /// The random number of the partition, if the disk has a GPT.
    pub partition: Option<[u8; 16]>,
}

/// The structures of a VirtIO device that a driver needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VirtioPart {
    Common,
    /// The multiplier tells how far apart the queues are.
    Notify {
        multiplier: u32,
    },
    Device,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkCard {
    pub vendor: u16,
    pub device: u16,
    pub wireless: bool,
    pub has_driver: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToManager {
    ShutDown,
    /// A person at this PC wants it.
    Restart,
    /// Ends a cell. The manager starts it again.
    EndCell(u8),
    /// Replaces what was at the same place.
    Attached(UsbDevice),
    Detached {
        place: Vec<u8>,
    },
    /// A device this driver is for does not work. Names it and the reason.
    Problem(String),
    /// The power should stay on until this cell got [`FromManager::SwitchOff`]
    /// and ended.
    NeedsNotice,
    /// What the storage found on a disk. Replaces what it said before.
    Disk {
        number: u32,
        name: String,
        about: String,
    },
    DiskGone {
        number: u32,
    },
    /// The storage has the file of this model, and it should run now. Empty for
    /// the one that came with EvolOS.
    RunModel {
        id: String,
    },
    /// The file that the model cell got does not run.
    ModelFailed(StartProblem),
    /// Comes with memory that holds a program. A person read it and agreed that
    /// it drives the device at this place. It replaces the last one.
    TryDriver {
        place: Vec<u8>,
    },
    /// Ends the driver on trial.
    EndDriver,
    /// Like [`ToManager::TryDriver`], for a driver that a person keeps. The number
    /// chooses one of [`DRIVER_CELLS`].
    RunDriver {
        number: u8,
        place: Vec<u8>,
    },
    StopDriver {
        number: u8,
    },
    /// Comes with one end of a channel for [`Service::View`]. The view starts in a
    /// new cell at this place, one of [`VIEW_CELLS`]. It replaces the last one.
    OpenView {
        place: u8,
        kind: ViewKind,
    },
    CloseView {
        place: u8,
    },
    /// A person chose this disk and agreed that everything on it is erased.
    Install(ChosenDisk),
    /// EvolOS started from this disk inside the PC and wants to save there.
    OpenStart(ChosenDisk),
    /// Whether the last [`FromManager::Store`] is done.
    Stored(bool),
    /// From the cell `updates`.
    Update(UpdateAnswer),
    /// The answer to [`FromManager::MayReplace`], as soon as it is true.
    Replace,
    Driver(DriverWish),
    /// Like [`ToManager::OpenView`], for the camera with this place among the USB
    /// devices. A person opened it. The last camera goes off.
    OpenCamera {
        place: u8,
        device: Vec<u8>,
    },
    /// The answer to [`FromManager::Check`]. In the middle of long work, the number
    /// of the last answer again says that the cell does not hang.
    Alive(u32),
    /// A manager of the unit wants it. Comes from the chat, and from the cell `devices`
    /// if the chat hangs. The PC keeps the password of its Wi-Fi for the next start.
    RestartFromAfar,
    /// The storage has done what it could for the next start.
    WifiKept,
    /// Only from the cell `devices`: a manager of the unit may see this screen, or operate
    /// this computer as well. The cell `remote` starts anew and gets [`Service::Session`],
    /// [`Service::PassedLine`] and [`Service::Show`], or [`Service::Operate`] in place of
    /// the last one. `devices` gets its channel for `Session` in any case. If `remote`
    /// cannot start, that one closes at once.
    OpenRemote(What),
    /// Only from the cell `devices`: ends the cell `remote`.
    CloseRemote,
    /// Only from the display: a person here stopped the session. `devices` hears
    /// [`FromManager::RemoteStopped`], and then the cell `remote` ends.
    StopRemote,
    /// Whether a person wants this part of EvolOS on this PC. Its cells do not start before
    /// the chat says so. The chat says it after each of its starts, and after each change.
    Part {
        part: SystemPart,
        is_here: bool,
    },
}

/// The cells for the drivers that a person keeps.
pub const DRIVER_CELLS: [&str; 4] = ["driver 1", "driver 2", "driver 3", "driver 4"];
/// The cells for open views.
pub const VIEW_CELLS: [&str; MOST_VIEWS] = ["view 1", "view 2", "view 3", "view 4"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    /// Pixels from one line to the next.
    pub stride: u32,
    pub blue_first: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    pub version: String,
    pub processor: String,
    pub cores: u32,
    pub memory_mib: u32,
    pub firmware: String,
    pub secure_boot: String,
    pub screen: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellState {
    Running,
    /// Ended and about to start again.
    Restarting,
    /// Ended too often, so the next try takes longer, or its program is missing.
    Failed,
    /// It found nothing to do on this PC.
    NotNeeded,
    /// It belongs to a part of EvolOS that nobody installed on this PC, or nobody said
    /// yet whether it is. That is no fault.
    NotInstalled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellInfo {
    pub name: String,
    pub state: CellState,
    pub restarts: u32,
    /// What the manager gave to the cell, in words.
    pub rights: String,
    /// Cells it can talk to.
    pub talks_to: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputEvent {
    /// Which devices the driver currently serves.
    Devices { keyboard: bool, mouse: bool },
    /// Number of the key as in the USB HID tables, for every kind of keyboard.
    Key { usage: u8, pressed: bool },
    /// Positive numbers go right and down.
    Move { x: i16, y: i16 },
    /// From 0 to [`POSITION_MAX`] on both axes.
    Position { x: u16, y: u16 },
    /// 0 is the left button.
    Button { button: u8, pressed: bool },
    /// Positive numbers scroll up.
    Wheel(i8),
}

pub const POSITION_MAX: u16 = 0x7FFF;

/// A key that went down or repeats, with what is held or switched on. It travels to other
/// versions in a [`Hand`], so its bytes stay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub usage: u8,
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    /// The right Alt key, which chooses a third character on many layouts.
    pub alt_graph: bool,
    pub caps_lock: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowEvent {
    /// Comes with memory to draw in: 0x00RRGGBB for each pixel, without gaps.
    Surface {
        width: u32,
        height: u32,
    },
    Key(Key),
    Pointer {
        x: u32,
        y: u32,
        pressed: bool,
    },
    /// Positive numbers scroll up.
    Wheel(i32),
    /// The last damage is on the screen.
    Shown,
    /// What is connected to this computer, whoever operates it.
    Devices {
        keyboard: bool,
        mouse: bool,
    },
    /// From somebody who operates this computer from another one, in their order. After
    /// each, the program says [`WindowRequest::Took`], and only then comes the next one. The
    /// others wait in the display. So at most one is still on its way after a person here
    /// stopped the session. Only [`Hand::LetGo`] waits for no answer, but it never
    /// overtakes another one.
    Far {
        /// See [`Hand`]. If the display lets the button go by itself, the last number
        /// comes a second time.
        count: u32,
        /// The [`Scene::number`] of the picture that this person had in front. 0: none.
        scene: u64,
        /// For a new press: the picture at this place has changed since then, all of a
        /// sudden. It counts only for a place of which the program itself does not know
        /// what is there, such as in a view with a cell of its own.
        moved: bool,
        hand: Hand,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowRequest {
    /// This part of the surface has new content. The next one has to wait for
    /// [`WindowEvent::Shown`].
    Damage(Area),
    /// What a person can answer from now on. Comes right before the
    /// [`WindowRequest::Damage`] that shows it. If no point changes with it, that one
    /// has the area of one point.
    Scene(Scene),
    /// Every [`WindowEvent::Far`] up to this number is done. There is one for each, in
    /// their order, because the numbers of the next session begin anew. It comes at once, and
    /// not only when the picture is ready: the person far away reads that the connection is
    /// slow if it does not come for a second.
    Took {
        count: u32,
        /// It did nothing, because what is there now is not what the person saw. A release
        /// that belongs to a refused press says nothing.
        missed: Option<Missed>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    pub fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub fn right(self) -> u32 {
        self.x.saturating_add(self.width)
    }

    pub fn bottom(self) -> u32 {
        self.y.saturating_add(self.height)
    }

    /// The smallest area around both.
    pub fn union(self, other: Area) -> Area {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Area {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }

    pub fn intersection(self, other: Area) -> Area {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Area {
            x,
            y,
            width: self.right().min(other.right()).saturating_sub(x),
            height: self.bottom().min(other.bottom()).saturating_sub(y),
        }
    }
}

/// The program numbers its conversations, so that late answers to an old one
/// can be recognized.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelRequest {
    /// Part of a message of the user. The last part starts the answer.
    Say {
        chat: u32,
        text: String,
        last: bool,
    },
    Stop,
    NewChat {
        chat: u32,
    },
    /// Comes before the next question of the user, who does not see it. Several
    /// belong together.
    Facts {
        chat: u32,
        text: String,
    },
    /// Comes before the next question of the user. Its answer is the
    /// description of a view and nothing else.
    View {
        chat: u32,
    },
    /// Comes after `View`. A small model chooses among the ready-made views in
    /// here, a large one may still build its own. Several belong together.
    Form {
        chat: u32,
        text: String,
    },
    /// Comes before the next question of the user, who wants an answer in words
    /// and no action.
    Words {
        chat: u32,
    },
    /// Comes after `View`: the description of the view that is open, which the
    /// wish changes. Several belong together.
    Open {
        chat: u32,
        text: String,
    },
    /// What is wrong with the view in parts that was answered last. The last
    /// part asks for a correction.
    Repair {
        chat: u32,
        text: String,
        last: bool,
    },
    /// Part of a question that stands alone: nothing goes with it and nobody
    /// remembers it. The last part starts the answer. Only a strong model
    /// answers, for the others it ends with [`End::Unable`].
    Ask {
        chat: u32,
        text: String,
        last: bool,
    },
    /// Comes before `Ask`: only a model answers that can see and that can search
    /// the web, and it may do both.
    Search {
        chat: u32,
    },
    /// Comes after `Search`: part of a photo. Several belong together.
    See {
        chat: u32,
        data: Vec<u8>,
    },
}

/// How the description of a view is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    /// One JSON object, for models that need to be guided.
    Json,
    /// Parts of the open view that change, or all parts of a new one.
    Parts,
    /// Parts that take the place of those in the answer so far.
    Repair,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelEvent {
    /// Getting ready, in percent.
    Loading(u8),
    /// Waits for a message in this conversation. Comes again if something of it
    /// changes.
    Ready {
        /// The model on this PC. Empty if it is not ready but another one is.
        name: String,
        chat: u32,
        /// Like in [`ModelEvent::Done`].
        left: u8,
    },
    /// There will be no answers, for this reason.
    Unavailable(String),
    /// Part of what was said before the program connected.
    History {
        user: bool,
        text: String,
        last: bool,
        /// How the answer ended. Means nothing for a question.
        end: End,
        /// The answer is the description of a view.
        view: bool,
    },
    /// Reading the message before the answer, in tokens.
    Reading {
        chat: u32,
        done: u32,
        total: u32,
    },
    Text {
        chat: u32,
        text: String,
    },
    Done {
        chat: u32,
        end: End,
        /// Room for this conversation that is still free, in percent. Nothing
        /// means that no question fits any more.
        left: u8,
        speed: Speed,
    },
    /// Who writes the answers from here on, `None` is the model on this PC.
    /// Until the first of these, it is that one.
    By(Option<RemoteModel>),
    /// The answer to `View` begins, or begins again because of a mistake or
    /// with another model. What came before no longer counts.
    Begins {
        chat: u32,
        format: Format,
    },
    /// The model thinks before it writes.
    Thinking {
        chat: u32,
    },
}

/// Why an answer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    Finished,
    Stopped,
    /// The model did not find an end by itself.
    TooLong,
    /// The conversation no longer fits into the memory of the model.
    Full,
    /// The model is gone.
    Interrupted,
    /// No model that is there can write this view.
    Unable,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speed {
    pub tokens: u32,
    pub milliseconds: u32,
}

/// A network frame or a part of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FramePart {
    pub first: bool,
    pub last: bool,
    pub data: Vec<u8>,
}

/// A card that works. A driver counts its cards from 0 on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardState {
    pub card: u8,
    pub vendor: u16,
    pub device: u16,
    pub address: [u8; 6],
    pub cable: bool,
    /// In megabits per second, if the card knows it. A wireless card tells what
    /// it really achieves, in coarse steps.
    pub speed: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrameEvent {
    /// Sent first for each card and after every change.
    State(CardState),
    Frame {
        card: u8,
        part: FramePart,
    },
    /// This card does not work. The reason continues the sentence "The card ...".
    Fault {
        card: u8,
        vendor: u16,
        device: u16,
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrameRequest {
    Frame { card: u8, part: FramePart },
}

/// How far the way into the internet works. Each step needs the ones before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetworkStage {
    NoCard,
    NoDriver,
    /// The driver has not said anything yet.
    Starting,
    NoCable,
    /// Asks the network for an address.
    Asking,
    /// Nobody gave an address.
    NoAddress,
    NoRouter,
    RouterSilent,
    /// Tries whether the internet can be reached.
    Checking,
    NamesFail,
    NoInternet,
    Online,
}

/// One line into the network. The network sends a list of at least one and at
/// most [`MAX_LINES`]. New connections prefer the first one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkState {
    pub stage: NetworkStage,
    /// The card in use, or the first one without a driver.
    pub card: Option<NetworkCard>,
    pub hardware_address: Option<[u8; 6]>,
    /// The network assigns the address.
    pub automatic: bool,
    pub address: Option<Address>,
    pub router: Option<Ipv4Addr>,
    pub names: Option<Ipv4Addr>,
    /// In megabits per second.
    pub speed: Option<u32>,
    /// Why the driver gave up. Continues the sentence "The card ...".
    pub problem: Option<String>,
}

/// An address and how many of its bits are the same in the whole network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    pub ip: Ipv4Addr,
    pub prefix: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetworkRequest {
    /// Tries again whether the internet can be reached.
    Check,
    /// A fixed address belongs to one card, the others get theirs from the
    /// network. Without a card, the first one that works gets it.
    Set {
        addressing: Addressing,
        card: Option<[u8; 6]>,
    },
    /// Looks for servers with models close to this PC, once. Other cells learn
    /// what it finds with [`ConnectionEvent::Found`].
    Search,
    /// The user named this server, so other cells may connect to it.
    Allow(SocketAddrV4),
    /// The person agreed to load pages from this site, see [`is_site`]. Only the
    /// cell for web pages may connect to it.
    AllowSite(String),
    /// No page is open any more.
    ForgetSites,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Addressing {
    Automatic,
    Fixed {
        address: Address,
        router: Option<Ipv4Addr>,
        /// Server that knows the addresses of names.
        names: Option<Ipv4Addr>,
    },
}

impl Addressing {
    /// Whether a computer can use these settings at all.
    pub fn is_usable(&self) -> bool {
        let Addressing::Fixed {
            address,
            router,
            names,
        } = *self
        else {
            return true;
        };
        let single = |ip: Ipv4Addr| !ip.is_loopback() && (1..224).contains(&ip.octets()[0]);
        if !single(address.ip) || !(1..=30).contains(&address.prefix) {
            return false;
        }
        let hosts = u32::MAX >> address.prefix;
        let is_host = |ip: Ipv4Addr| ![0, hosts].contains(&(ip.to_bits() & hosts));
        let is_near = |ip: Ipv4Addr| (ip.to_bits() ^ address.ip.to_bits()) & !hosts == 0;
        is_host(address.ip)
            && router.is_none_or(|ip| ip != address.ip && is_near(ip) && is_host(ip))
            && names.is_none_or(single)
    }
}

/// Splits text into parts that fit into a message. Empty text has one part.
pub fn parts(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    core::iter::from_fn(move || {
        let text = rest?;
        let (part, after) = text.split_at(text.floor_char_boundary(MAX_TEXT));
        rest = (!after.is_empty()).then_some(after);
        Some(part)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_cell::api::MAX_MESSAGE;

    #[test]
    fn text_is_split_between_letters() {
        let text = "ä€😀x".repeat(500);
        let all: Vec<&str> = parts(&text).collect();
        assert!(all.len() > 1 && all.iter().all(|part| part.len() <= MAX_TEXT));
        assert_eq!(all.concat(), text);
        assert_eq!(parts("").collect::<Vec<_>>(), [""]);
        let mut join = TextJoin::default();
        for _ in 0..2 {
            let (last, before) = all.split_last().unwrap();
            assert!(before.iter().all(|part| join.add(part, false).is_none()));
            assert_eq!(join.add(last, true).as_ref(), Some(&text));
        }
    }

    #[test]
    fn the_states_of_all_lines_fit_into_a_message() {
        let state = NetworkState {
            stage: NetworkStage::RouterSilent,
            card: Some(NetworkCard {
                vendor: u16::MAX,
                device: u16::MAX,
                wireless: true,
                has_driver: true,
            }),
            hardware_address: Some([255; 6]),
            automatic: true,
            address: Some(Address {
                ip: Ipv4Addr::BROADCAST,
                prefix: 32,
            }),
            router: Some(Ipv4Addr::BROADCAST),
            names: Some(Ipv4Addr::BROADCAST),
            speed: Some(u32::MAX),
            problem: Some("x".repeat(MAX_PROBLEM)),
        };
        let states = vec![state; MAX_LINES];
        assert!(link::encode(&states).len() <= MAX_MESSAGE);
    }

    #[test]
    fn the_longest_text_fits_into_a_message() {
        let event = ModelEvent::Text {
            chat: u32::MAX,
            text: "x".repeat(MAX_TEXT),
        };
        assert!(link::encode(&event).len() <= MAX_MESSAGE);
    }

    #[test]
    fn the_longest_lists_and_data_fit_into_a_message() {
        let model = RemoteModel {
            server: Server::Computer(SocketAddrV4::new(Ipv4Addr::BROADCAST, u16::MAX)),
            name: "x".repeat(MAX_MODEL_NAME),
        };
        let all = ModelsRequest::Use(vec![model.clone(); MAX_CHOSEN]);
        assert!(link::encode(&all).len() <= MAX_MESSAGE);
        for length in 1..=MAX_MODEL_NAME {
            let model = RemoteModel {
                server: Server::Cloud(Cloud::Claude),
                name: "x".repeat(length),
            };
            let mut all = Vec::new();
            while has_room(&all, &model.name) {
                all.push(model.clone());
            }
            assert!((8..=MAX_CLOUD_MODELS).contains(&all.len()));
            assert!(link::encode(&KeysEvent::Models(all.clone())).len() <= MAX_MESSAGE);
            assert!(link::encode(&CloudEvent::Models(all)).len() <= MAX_MESSAGE);
        }
        let open = KeysRequest::Open("x".repeat(MAX_PASSPHRASE));
        assert!(link::encode(&open).len() <= MAX_MESSAGE);
        let create = KeysRequest::Create("x".repeat(MAX_PASSPHRASE));
        assert!(link::encode(&create).len() <= MAX_MESSAGE);
        let file = KeyFileRequest::Save {
            base: u32::MAX,
            data: vec![255; MAX_TEXT],
            last: true,
        };
        assert!(link::encode(&file).len() <= MAX_MESSAGE);
        let file = KeyFileEvent::Content {
            data: vec![0xFF; MAX_TEXT],
            last: true,
        };
        assert!(link::encode(&file).len() <= MAX_MESSAGE);
        let file = OwnFilesEvent::File(OwnFile {
            number: u32::MAX,
            folder: "\u{1D11E}".repeat(MAX_FOLDER_NAME),
            name: "\u{1D11E}".repeat(MAX_FILE_NAME),
            bytes: u64::MAX,
        });
        assert!(link::encode(&file).len() <= MAX_MESSAGE);
        let find = OwnFilesRequest::Find(vec!["x".repeat(MAX_ENDING); MAX_ENDINGS]);
        assert!(link::encode(&find).len() <= MAX_MESSAGE);
        let state = PlayerState {
            file: Some(u32::MAX),
            title: "\u{1D11E}".repeat(MAX_TITLE),
            artist: "\u{1D11E}".repeat(MAX_TITLE),
            position: u64::MAX,
            length: Some(u64::MAX),
            playing: Playing::Failed(PlayerProblem::Unknown),
        };
        assert!(link::encode(&state).len() <= MAX_MESSAGE);
        let (data, last) = (vec![0xFF; MAX_TEXT], true);
        let state = ControlEvent::State {
            data: data.clone(),
            last,
        };
        assert!(link::encode(&state).len() <= MAX_MESSAGE);
        let keep = ControlRequest::Keep {
            data: data.clone(),
            last,
            at_once: true,
        };
        assert!(link::encode(&keep).len() <= MAX_MESSAGE);
        let saved = DeviceListEvent::Automation {
            data: data.clone(),
            last,
        };
        assert!(link::encode(&saved).len() <= MAX_MESSAGE);
        let save = DeviceListRequest::SaveAutomation {
            data: data.clone(),
            last,
        };
        assert!(link::encode(&save).len() <= MAX_MESSAGE);
        let saved = DeviceListEvent::Unit {
            data: data.clone(),
            last,
        };
        assert!(link::encode(&saved).len() <= MAX_MESSAGE);
        let save = DeviceListRequest::SaveUnit { data, last };
        assert!(link::encode(&save).len() <= MAX_MESSAGE);
        let save = TaskFileRequest::Save {
            data: vec![0xFF; MAX_TEXT],
            last: true,
        };
        assert!(link::encode(&save).len() <= MAX_MESSAGE);
        let content = TaskFileEvent::Content {
            data: vec![0xFF; MAX_TEXT],
            last: true,
        };
        assert!(link::encode(&content).len() <= MAX_MESSAGE);
        let put = TaskRequest::Put(NewTask {
            key: "x".repeat(MAX_TASK_KEY),
            title: "x".repeat(MAX_TASK_TITLE),
            text: "x".repeat(MAX_TASK_TEXT),
            step: "x".repeat(MAX_TASK_STEP),
            thing: "x".repeat(MAX_TASK_THING),
            tags: vec![TaskTag::Operator; TaskTag::COUNT],
            ago: core::time::Duration::MAX,
            until: Some(u64::MAX),
        });
        assert!(link::encode(&put).len() <= MAX_MESSAGE);
        let task = TasksEvent::Task(Task {
            id: u32::MAX,
            part: TaskPart(u8::MAX),
            title: "x".repeat(MAX_TASK_TITLE),
            text: "x".repeat(MAX_TASK_TEXT),
            step: "x".repeat(MAX_TASK_STEP),
            thing: "x".repeat(MAX_TASK_THING),
            tags: vec![TaskTag::Operator; TaskTag::COUNT],
            state: TaskState::NotNow,
            is_over: true,
            by_person: true,
            since: Some(u64::MAX),
            finished: Some(u64::MAX),
            until: Some(u64::MAX),
        });
        assert!(link::encode(&task).len() <= MAX_MESSAGE);
        let data = ConnectionEvent::Data {
            id: u32::MAX,
            data: vec![0xFF; MAX_TEXT],
        };
        assert!(link::encode(&data).len() <= MAX_MESSAGE);
        let view = ViewsEvent::Content {
            place: u8::MAX,
            data: vec![0xFF; MAX_TEXT],
            last: true,
        };
        assert!(link::encode(&view).len() <= MAX_MESSAGE);
        let driver = SharingRequest::Driver {
            id: u32::MAX,
            part: DriverPart::Description("x".repeat(MAX_TEXT)),
            last: true,
        };
        assert!(link::encode(&driver).len() <= MAX_MESSAGE);
        let get = FetchRequest::Get {
            id: u32::MAX,
            address: "x".repeat(MAX_TEXT),
        };
        assert!(link::encode(&get).len() <= MAX_MESSAGE);
        let file = FetchEvent::Data {
            id: u32::MAX,
            data: vec![0xFF; MAX_TEXT],
        };
        assert!(link::encode(&file).len() <= MAX_MESSAGE);
        let send = InternetRequest::Send {
            id: u32::MAX,
            data: vec![0xFF; MAX_TEXT],
        };
        assert!(link::encode(&send).len() <= MAX_MESSAGE);
        let write = BlockRequest::Write {
            disk: u32::MAX,
            block: u64::MAX,
            data: vec![0xFF; BLOCK],
        };
        assert!(link::encode(&write).len() <= MAX_MESSAGE);
        let set = SettingsRequest::Set {
            name: "x".repeat(MAX_SETTING_NAME),
            value: "x".repeat(MAX_SETTING_VALUE),
        };
        assert!(link::encode(&set).len() <= MAX_MESSAGE);
        let offer = LibraryEvent::Offer(ModelOffer {
            id: "x".repeat(MAX_OFFER_ID),
            name: "x".repeat(MAX_OFFER_TEXT),
            about: "x".repeat(MAX_OFFER_ABOUT),
            license: "x".repeat(MAX_OFFER_TEXT),
            source: "x".repeat(MAX_OFFER_TEXT),
            bytes: u64::MAX,
            memory_mib: u32::MAX,
            state: ModelState::Loading { done: u64::MAX },
            is_included: true,
        });
        assert!(link::encode(&offer).len() <= MAX_MESSAGE);
        let post = PostRequest::<PostPlace>::Data {
            id: u32::MAX,
            data: vec![u8::MAX; MAX_TEXT],
        };
        assert!(link::encode(&post).len() <= MAX_MESSAGE);
        let files = ModelFilesEvent::Files(vec![
            StickModel {
                id: "x".repeat(MAX_OFFER_ID),
                bytes: u32::MAX,
                memory_mib: u32::MAX
            };
            8
        ]);
        assert!(link::encode(&files).len() <= MAX_MESSAGE);
        let data = ModelFilesEvent::Data(vec![0xFF; MAX_TEXT]);
        assert!(link::encode(&data).len() <= MAX_MESSAGE);
        let write = ModelFilesRequest::Write(vec![0xFF; MAX_TEXT]);
        assert!(link::encode(&write).len() <= MAX_MESSAGE);
        let report = FromManager::Hardware {
            text: "x".repeat(MAX_TEXT),
            last: true,
        };
        assert!(link::encode(&report).len() <= MAX_MESSAGE);
        let device = UsbDevice {
            place: vec![0xFF; MAX_PLACE],
            vendor: u16::MAX,
            product: u16::MAX,
            classes: vec![u32::MAX; MAX_CLASSES],
            name: "😀".repeat(MAX_DEVICE_NAME),
            used_as: "😀".repeat(MAX_DEVICE_NAME),
            endpoints: vec![
                UsbEndpoint {
                    address: u8::MAX,
                    kind: UsbKind::Interrupt,
                    size: u16::MAX,
                    interface: u8::MAX
                };
                MAX_ENDPOINTS
            ],
            pci: Some(PciRange {
                bar: u8::MAX,
                bytes: u32::MAX,
                are_ports: true,
                reaches_all_memory: true,
            }),
        };
        let state = WorkshopEvent::State(WorkshopState {
            step: Step::Works,
            device: device.clone(),
            source: u32::MAX,
            corrections: u8::MAX,
        });
        assert!(link::encode(&state).len() <= MAX_MESSAGE);
        assert!(link::encode(&ToManager::Attached(device)).len() <= MAX_MESSAGE);
        let paper = WorkshopEvent::Paper {
            paper: Paper::Problem,
            text: "x".repeat(MAX_TEXT),
            first: true,
        };
        assert!(link::encode(&paper).len() <= MAX_MESSAGE);
        let control = UsbRequest::Control {
            kind: u8::MAX,
            request: u8::MAX,
            value: u16::MAX,
            index: u16::MAX,
            data: vec![0xFF; MAX_USB],
            length: u16::MAX,
        };
        assert!(link::encode(&control).len() <= MAX_MESSAGE);
        let packets = UsbEvent::Packets {
            endpoint: u8::MAX,
            part: u8::MAX,
            lengths: vec![LOST; 256],
        };
        assert!(link::encode(&packets).len() <= MAX_MESSAGE);
        let function = evolos_device::Function {
            name: "x"
                .repeat(evolos_device::MAX_NAME)
                .as_str()
                .try_into()
                .unwrap(),
            pin: u8::MAX,
            kind: evolos_device::Kind::Output {
                active_low: true,
                safe: true,
            },
        };
        let functions = vec![function; evolos_device::MAX_FUNCTIONS];
        let describe = DevicesRequest::Describe {
            id: u32::MAX,
            device: evolos_device::PublicKey([u8::MAX; 32]),
            functions: functions.clone(),
        };
        assert!(link::encode(&describe).len() <= MAX_MESSAGE);
        let introduced = DevicesEvent::Introduced(IntroductionInfo {
            introduction: Introduction {
                asks: evolos_device::PublicKey([u8::MAX; 32]),
                name: "x".repeat(evolos_device::MAX_NAME),
                acts: evolos_device::PublicKey([u8::MAX; 32]),
                function: "x".repeat(evolos_device::MAX_NAME),
            },
            state: IntroductionState::Ending {
                asks: true,
                acts: true,
            },
        });
        assert!(link::encode(&introduced).len() <= MAX_MESSAGE);
        let thing = AutomationEvent::Thing(Thing {
            id: ThingId {
                owner: [u8::MAX; 16],
                name: "x".repeat(evolos_device::MAX_NAME),
            },
            kind: ThingKind::Contact,
            // A character can have four bytes.
            about: "\u{1F4A1}".repeat(MAX_SAID),
            harm: Harm::Possible,
            from: "x".repeat(evolos_device::MAX_NAME),
            room: Some("x".repeat(MAX_TAG)),
            desired: Some(true),
            reported: Some(true),
            measured: Some(core::time::Duration::MAX),
            changed_elsewhere: Some(core::time::Duration::MAX),
            is_reached: true,
            may_switch: true,
        });
        assert!(link::encode(&thing).len() <= MAX_MESSAGE);
        let changed = DevicesEvent::Changed {
            device: evolos_device::PublicKey([u8::MAX; 32]),
            functions,
        };
        assert!(link::encode(&changed).len() <= MAX_MESSAGE);
        let tag = Tag {
            group: Some("x".repeat(MAX_TAG)),
            value: "x".repeat(MAX_TAG),
        };
        let device = DevicesEvent::Device(DeviceInfo {
            key: evolos_device::PublicKey([u8::MAX; 32]),
            kind: DeviceKind::Computer,
            offers: Offers { functions: true },
            standing: Standing::Fine,
            name: "x".repeat(evolos_device::MAX_NAME),
            tags: vec![tag; MAX_TAGS],
            rights: evolos_device::Rights::ALL,
            is_connected: true,
            is_refused: false,
            address: Some("[ff::ff]:65535".parse().unwrap()),
            last_contact: Some(core::time::Duration::MAX),
            chip: "x".repeat(evolos_device::MAX_NAME),
            firmware: "x".repeat(evolos_device::MAX_NAME),
            functions: u8::MAX,
            updates: Updates::Automatic,
            update: Update::Failed {
                version: "x".repeat(16),
                problem: DeviceProblem::Unconfirmed,
            },
        });
        assert!(link::encode(&device).len() <= MAX_MESSAGE);
        let network = evolos_device::NetworkName::try_from("x".repeat(32).as_str()).unwrap();
        let details = DevicesEvent::Details {
            device: evolos_device::PublicKey([u8::MAX; 32]),
            details: Box::new(DeviceDetails {
                own_name: "x".repeat(evolos_device::MAX_NAME),
                id: [u8::MAX; 6],
                uptime_seconds: u32::MAX,
                free_memory: u32::MAX,
                start: evolos_device::Start::Other,
                network: Some(evolos_device::NetworkStatus {
                    kept: Some(network.clone()),
                    link: evolos_device::Link::Connected {
                        name: network.clone(),
                        addresses: core::iter::repeat_n("ff::ff".parse().unwrap(), 4).collect(),
                        signal: i8::MIN,
                    },
                    change: evolos_device::Change::Failed(
                        network,
                        evolos_device::NetworkProblem::Other,
                    ),
                }),
                parts: u8::MAX,
            }),
        };
        assert!(link::encode(&details).len() <= MAX_MESSAGE);
        let value = evolos_device::Value {
            what: "x".repeat(16).as_str().try_into().unwrap(),
            unit: "x".repeat(8).as_str().try_into().unwrap(),
            thousandths: i32::MIN,
        };
        let part = DevicesEvent::Part {
            device: evolos_device::PublicKey([u8::MAX; 32]),
            index: u8::MAX,
            part: PartInfo {
                part: evolos_device::Part {
                    address: u8::MAX,
                    name: "x".repeat(16).as_str().try_into().unwrap(),
                    certain: true,
                    works: true,
                },
                values: vec![value; evolos_device::MAX_VALUES],
            },
        };
        assert!(link::encode(&part).len() <= MAX_MESSAGE);
        let picture = DevicesEvent::Picture {
            device: evolos_device::PublicKey([u8::MAX; 32]),
            width: u16::MAX,
            height: u16::MAX,
            start: u16::MAX,
            dots: vec![u8::MAX; evolos_device::PICTURE_PART],
        };
        assert!(link::encode(&picture).len() <= MAX_MESSAGE);
        let disk = ToManager::Disk {
            number: u32::MAX,
            name: "€".repeat(MAX_DEVICE_NAME),
            about: "€".repeat(MAX_ABOUT),
        };
        assert!(link::encode(&disk).len() <= MAX_MESSAGE);
        let disk = SettingsEvent::Disk(DiskInfo {
            number: u32::MAX,
            name: "€".repeat(MAX_DEVICE_NAME),
            bytes: u64::MAX,
            content: DiskContent::Empty,
            about: "€".repeat(MAX_ABOUT),
            is_start: true,
            inside: Some(InnerDisk {
                number: u32::MAX,
                block: u32::MAX,
            }),
        });
        assert!(link::encode(&disk).len() <= MAX_MESSAGE);
        let chosen = FromManager::OpenDisk(ChosenDisk {
            number: u32::MAX,
            bytes: u64::MAX,
            name: "€".repeat(MAX_DEVICE_NAME),
        });
        assert!(link::encode(&chosen).len() <= MAX_MESSAGE);
    }

    #[test]
    fn messages_survive_the_way() {
        let message = FromManager::Cell {
            index: 3,
            cell: CellInfo {
                name: "chat".into(),
                state: CellState::Restarting,
                restarts: 2,
                rights: "none".into(),
                talks_to: "display".into(),
            },
        };
        assert_eq!(link::decode(&link::encode(&message)), Some(message));
    }

    #[test]
    fn unusable_addresses_are_recognized() {
        let fixed = |ip: &str, prefix, router: &str, names: &str| Addressing::Fixed {
            address: Address {
                ip: ip.parse().unwrap(),
                prefix,
            },
            router: router.parse().ok(),
            names: names.parse().ok(),
        };
        assert!(Addressing::Automatic.is_usable());
        assert!(fixed("192.168.1.50", 24, "192.168.1.1", "9.9.9.9").is_usable());
        assert!(fixed("10.0.0.5", 8, "10.200.0.1", "").is_usable());
        assert!(fixed("172.16.0.1", 30, "", "").is_usable());
        for wrong in [
            fixed("192.168.1.50", 0, "", ""),
            fixed("192.168.1.50", 31, "", ""),
            fixed("192.168.1.50", 200, "", ""),
            fixed("192.168.1.0", 24, "", ""),
            fixed("192.168.1.255", 24, "", ""),
            fixed("127.0.0.1", 8, "", ""),
            fixed("0.0.0.0", 24, "", ""),
            fixed("224.0.0.1", 24, "", ""),
            fixed("255.255.255.255", 24, "", ""),
            fixed("192.168.1.50", 24, "192.168.2.1", ""),
            fixed("192.168.1.50", 24, "192.168.1.50", ""),
            fixed("192.168.1.50", 24, "192.168.1.255", ""),
            fixed("192.168.1.50", 24, "", "0.0.0.0"),
        ] {
            assert!(!wrong.is_usable(), "{wrong:?}");
        }
    }

    #[test]
    fn the_longest_list_of_cards_fits_into_a_message() {
        let card = NetworkCard {
            vendor: u16::MAX,
            device: u16::MAX,
            wireless: true,
            has_driver: true,
        };
        let cards = FromManager::NetworkCards(vec![card; MAX_CARDS]);
        assert!(link::encode(&cards).len() <= MAX_MESSAGE);
    }

    #[test]
    fn nonsense_is_ignored() {
        assert_eq!(link::decode::<ModelEvent>(&[]), None);
        assert_eq!(link::decode::<ModelEvent>(&[200, 1, 2]), None);
        let length_beyond_the_message = [0, 1, 255, 255, 255, 15];
        assert_eq!(
            link::decode::<ModelRequest>(&length_beyond_the_message),
            None
        );
        let mut long = link::encode(&ModelRequest::Stop);
        long.push(0);
        assert_eq!(link::decode::<ModelRequest>(&long), None);
    }

    #[test]
    fn areas_never_overflow() {
        let area = |x, y, width, height| Area {
            x,
            y,
            width,
            height,
        };
        let (a, b) = (area(2, 2, 4, 4), area(4, 0, 9, 3));
        assert_eq!(a.union(b), area(2, 0, 11, 6));
        assert_eq!(a.intersection(b), area(4, 2, 2, 1));
        assert!(a.intersection(area(6, 0, 9, 9)).is_empty());
        assert_eq!(a.union(Area::default()), a);
        let huge = area(u32::MAX, u32::MAX, u32::MAX, u32::MAX);
        assert!(a.intersection(huge).is_empty());
    }
}
