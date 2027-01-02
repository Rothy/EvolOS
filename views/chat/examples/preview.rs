//! Writes pictures of the chat and of Setup, to check their look without
//! starting EvolOS:
//! `cargo run -p evolos-chat --example preview --target <your PC> -- <folder>`

use evolos_actions::{Call, Layout};
use evolos_automation_view::Action as ThingChange;
use evolos_chat::app::{Action, App};
use evolos_device::{Function, Kind, PublicKey, Rights};
use evolos_elements::paint::Picture;
use evolos_protocol::{
    Address, AutomationEvent, CellInfo, CellState, Cloud, Computer, DRIVER_CELLS, DeviceIds,
    DeviceInfo, DeviceKind, DevicesEvent, DevicesState, DiskContent, DiskInfo, End, ForDevices,
    FromManager, FunctionInfo, Harm, InnerDisk, InstallEvent, KeepProblem, Keeping, Key,
    KeyFileFault, KeysEvent, KeysState, LibraryEvent, LibraryProblem, Limit, ListProblem,
    MixerState, ModelEvent, ModelList, ModelOffer, ModelState, ModelsEvent, Net, NetworkCard,
    NetworkStage, NetworkState, Offers, OwnFile, OwnFilesEvent, Paper, PcOrder, PciRange,
    PlayerProblem, PlayerState, Playing, Question, RemoteModel, RemoteQuestion, RemoteWish,
    RoomPart, RoomView, Safety, Said, Saving, Sensor, Server, SettingsEvent, SharingEvent,
    SharingProblem, Shown, Side, SignIn, Speed, Step, SystemPart, Tag, Thing, ThingId, ThingKind,
    TimeEvent, TimeSource, UpdateProblem, UpdateState, UsbDevice, UsbEndpoint, UsbKind, Use,
    Watched, WifiEvent, WifiNetwork, WifiProblem, WifiState, WindowEvent, WorkshopEvent,
    WorkshopState, in_parts, keys,
};
use evolos_setup::{Action as Change, Section};
use evolos_workshop_view::Action as WorkshopChange;
use std::{net::Ipv4Addr, path::PathBuf, time::Duration};

#[path = "preview/arriving.rs"]
mod arriving;
#[path = "preview/screens.rs"]
mod screens;
#[path = "preview/upcycling.rs"]
mod upcycling;

const HARDWARE: &str = "EvolOS hardware report 1

This PC
EvolOS: 0.2.0
Model: Example, Book 5
Processor: Example Processor 3.00 GHz, 4 cores
Memory: 8064 MB
Screen: 1920 x 1080
Firmware: UEFI 2.5, Example
Secure Boot: off
Devices: can reach all memory: this PC has no Intel VT-d, or it is off in the firmware

No driver yet
Sound: Intel, 8086:a348, class 040300, revision 10, subsystem 1462:7b98, PCI 00:1f.3
Wi-Fi card: Intel, 8086:3166, class 028000, revision 99, PCI 02:00.0
Card reader: 0bda:0129, class ff0000, USB 1-5

With a driver
Webcam: HD Pro Webcam C920, 046d:082d, class 0e0100 0e0200 010100, USB 1-3.2
NVMe disk: Samsung, 144d:a808, class 010802, revision 00, subsystem 144d:a801, PCI 01:00.0
USB controller: Intel, 8086:a36d, class 0c0330, revision 10, PCI 00:14.0, driver usb
Input device: USB Keyboard, 046d:c31c, class 030101, USB 1-4, used as keyboard
";

const ANSWER: &str = "An operating system is the **first program** that runs on a PC. It shares \
the machine between all other programs:\n\n1. It gives each program its own memory.\n2. It \
decides who may use the processor.\n3. It talks to the devices, for example with a `driver`.\n\n\
```\nlet cell = spawner.spawn(\"chat\");\ncell.kill();\n```\n\nWithout it, every program would \
have to do all of this alone.";

const DESCRIPTION: &str = "# Card reader (CCID)\n\nThe reader takes messages of 10 bytes over \
bulk endpoint 0x02 and answers over 0x82.\n\n- `0x65` PC_to_RDR_GetSlotStatus asks for the slot \
[CCID 1.1, 6.1.4]\n- `0x81` RDR_to_PC_SlotStatus is the answer [CCID 1.1, 6.2.2]\n\nIt \
reports a card with the lowest two bits of byte 7.";

const VIEW: &str = include_str!("../../made/examples/every-element.json");
const SOLITAIRE: &str = include_str!("../../../sdk/parts/examples/solitaire.txt");

type Size = (u32, u32);
const WIDE: Size = (1920, 1080);
const USUAL: Size = (1366, 768);
const OLD: Size = (1024, 768);
const SMALL: Size = (800, 600);
const TINY: Size = (320, 200);
const SIZES: [Size; 5] = [WIDE, USUAL, (1280, 800), OLD, SMALL];

const NAMES: [(&str, &str); 14] = [
    ("", "Notes"),
    ("🌿", "Watering plan"),
    ("🛒", "Shopping"),
    ("", "Split a bill"),
    ("⏱", "Tea timer"),
    ("📅", "Calendar of the family"),
    ("", "Paint"),
    ("🎲", "Dice"),
    ("", "Habits"),
    ("", "Packing for the summer holidays"),
    ("☀", "Weather"),
    ("", "Amazon"),
    ("💰", "Budget"),
    ("♠", "Solitaire"),
];

const OWN: &str = "Qwen3 1.7B";
const LARGE: &str = "qwen3-4b";

struct Pictures {
    app: App,
    folder: PathBuf,
    chat: u32,
}

impl Pictures {
    fn save(&mut self, name: &str, (width, height): Size) {
        let app = &mut self.app;
        app.window(WindowEvent::Surface { width, height });
        app.view();
        let items = app.view();
        let mut picture = Picture::new(width as i32, height as i32);
        picture.paint(&items, picture.whole(), &mut app.fonts);
        let mut data = format!("P6 {width} {height} 255\n").into_bytes();
        for pixel in picture.pixels {
            data.extend_from_slice(&pixel.to_be_bytes()[1..]);
        }
        std::fs::write(self.folder.join(format!("{name}.ppm")), data).expect("the picture");
    }

    fn section(&mut self, section: Section, name: &str, size: Size) {
        self.app.act(Action::Open(section));
        self.save(name, size);
    }

    /// The lower end of the open section.
    fn lower_end(&mut self, name: &str, size: Size) {
        let (width, height) = size;
        self.app.window(WindowEvent::Surface { width, height });
        self.app.view();
        self.app.setup.wheel(-1000);
        self.save(name, size);
    }

    fn state(&mut self, state: ModelState) {
        let id = LARGE.into();
        self.app.setup.library(LibraryEvent::State { id, state });
    }

    fn time(&mut self, source: TimeSource) {
        // 24 December 2026, 15:04 UTC.
        let started = 1_798_124_640_000;
        let clock = &mut self.app.setup.clock;
        clock.event(TimeEvent::Time { started, source });
    }

    fn write(&mut self, text: &str) {
        let (chat, text) = (self.chat, text.into());
        self.app.model(ModelEvent::Text { chat, text });
    }

    fn answer(&mut self, text: &str) {
        self.write(text);
        self.end(End::Finished);
    }

    fn end(&mut self, end: End) {
        self.app.model(ModelEvent::Done {
            chat: self.chat,
            end,
            left: 90,
            speed: Speed {
                tokens: 130,
                milliseconds: 12_400,
            },
        });
    }

    fn forget(&mut self) {
        self.app.act(Action::ForgetChat);
        self.chat += 1;
        self.app.model(ModelEvent::Ready {
            name: OWN.into(),
            chat: self.chat,
            left: 100,
        });
    }

    fn type_text(&mut self, text: &str) {
        for letter in text.chars() {
            let usage = match letter.to_ascii_lowercase() {
                ' ' => keys::SPACE,
                letter => keys::A + (letter as u8 - b'a'),
            };
            let shift = letter.is_uppercase();
            let key = Key {
                usage,
                shift,
                ..Key::default()
            };
            self.app.window(WindowEvent::Key(key));
        }
    }

    fn enter(&mut self, text: &str) {
        for letter in text.chars() {
            self.app.write(letter);
        }
        self.app.act(Action::Send);
    }
}

fn offers() -> [ModelOffer; 4] {
    let offer = |id: &str, name: &str, about: &str, bytes, memory_mib, state| ModelOffer {
        id: id.into(),
        name: name.into(),
        about: about.into(),
        license: "Apache-2.0".into(),
        source: "huggingface.co".into(),
        bytes,
        memory_mib,
        state,
        is_included: id == "own",
    };
    use ModelState::{Offered, Running};
    let small = "The smallest and fastest one. Good for short questions, but it makes more \
                 mistakes.";
    let own = "Comes with EvolOS. Answers everyday questions, quickly on most PCs.";
    let large = "Knows more and makes fewer mistakes, but takes about twice as long for each \
                 answer.";
    [
        offer("small", "Qwen3 0.6B", small, 396_705_472, 1280, Offered),
        offer("own", OWN, own, 1_107_409_472, 2112, Running),
        offer(LARGE, "Qwen3 4B", large, 2_497_281_312, 5632, Offered),
        offer("example", "Example", large, 4_100_000_000, 10_240, Offered),
    ]
}

fn updates(all: &mut Pictures) {
    let version = || "0.3.0".into();
    let loading = |is_waiting| UpdateState::Loading {
        version: version(),
        done: 5_000_000,
        bytes: 12_400_000,
        is_waiting,
    };
    let available = UpdateState::Available {
        version: version(),
        bytes: 12_400_000,
    };
    let problem = UpdateProblem::DidNotWork { version: version() };
    for (state, name, size) in [
        (UpdateState::NoKey, "updates-no-key", OLD),
        (UpdateState::Newest, "updates-newest", WIDE),
        (available, "updates-available", USUAL),
        (loading(false), "updates-loading", OLD),
        (loading(true), "updates-waiting", SMALL),
        (
            UpdateState::NextStart { version: version() },
            "updates-ready",
            USUAL,
        ),
        (UpdateState::Failed(problem), "updates-failed", OLD),
        (UpdateState::Unknown, "updates", OLD),
    ] {
        all.app.setup.updates(state);
        all.section(Section::Updates, name, size);
    }
}

fn disks() -> [DiskInfo; 5] {
    let disk = |number, name: &str, bytes, content| DiskInfo {
        number,
        name: name.into(),
        bytes,
        content,
        about: String::new(),
        is_start: number == 1,
        inside: (number != 1).then_some(InnerDisk { number, block: 512 }),
    };
    use DiskContent::{Data, Empty, Unknown, Windows};
    [
        disk(1, "SanDisk Ultra", 61_530_439_680, Data),
        disk(2, "Samsung SSD 980 1TB", 1_000_204_886_016, Windows),
        disk(3, "WD Blue SN570 500GB", 500_107_862_016, Empty),
        disk(4, "Example Card 16GB", 15_931_539_456, Empty),
        disk(5, "ST2000DM008", 2_000_398_934_016, Unknown),
    ]
}

fn network() -> NetworkState {
    NetworkState {
        stage: NetworkStage::Online,
        card: Some(NetworkCard {
            vendor: 0x10EC,
            device: 0x8168,
            wireless: false,
            has_driver: true,
        }),
        hardware_address: Some([0x52, 0x54, 0, 0x12, 0x34, 0x56]),
        automatic: true,
        address: Some(Address {
            ip: Ipv4Addr::new(192, 168, 1, 50),
            prefix: 24,
        }),
        router: Some(Ipv4Addr::new(192, 168, 1, 1)),
        names: Some(Ipv4Addr::new(192, 168, 1, 1)),
        speed: Some(1000),
        problem: None,
    }
}

fn remote(server: &str, name: &str) -> RemoteModel {
    RemoteModel {
        server: Server::Computer(server.parse().expect("an address")),
        name: name.into(),
    }
}

fn cloud(cloud: Cloud, name: &str) -> RemoteModel {
    RemoteModel {
        server: Server::Cloud(cloud),
        name: name.into(),
    }
}

fn start(app: &mut App) {
    let device = "PCI devices, device memory (its devices can reach all memory)";
    let ask = "see the list of cells, ask to end cells and to switch off";
    let screen = "draw on the screen";
    let cards = "see which network cards exist";
    use CellState::{NotNeeded, Running};
    let cells = [
        ("display", Running, 0, screen, "ps2, usb, chat"),
        ("chat", Running, 0, ask, "display, picker, network"),
        ("model", Running, 0, "read the model file", "picker"),
        ("picker", Running, 0, "nothing", "chat, model, network"),
        ("network", Running, 0, cards, "chat, picker, virtnet"),
        ("ps2", NotNeeded, 0, "keyboard ports", "display"),
        ("virtnet", Running, 0, device, "network"),
        ("usb", Running, 1, device, "display"),
    ];
    for (index, (name, state, restarts, rights, talks_to)) in (0..).zip(cells) {
        let cell = CellInfo {
            name: name.into(),
            state,
            restarts,
            rights: rights.into(),
            talks_to: talks_to.into(),
        };
        app.manager(FromManager::Cell { index, cell });
    }
    app.manager(FromManager::PartSize {
        part: SystemPart::Music,
        bytes: 1_900_000,
    });
    app.manager(FromManager::Computer(Computer {
        version: "0.2.0".into(),
        processor: "Example Processor 3.00 GHz".into(),
        cores: 4,
        memory_mib: 8064,
        firmware: "UEFI 2.5, Example".into(),
        secure_boot: "off".into(),
        screen: "1920 x 1080".into(),
    }));
    app.window(WindowEvent::Devices {
        keyboard: true,
        mouse: true,
    });
    app.tick(Duration::ZERO);
    app.model_connected();
}

fn first_start(all: &mut Pictures) {
    all.app.model(ModelEvent::Loading(40));
    all.save("loading", SMALL);
    all.app.settings(SettingsEvent::AllSent);
    all.save("first-without-anything", OLD);
    all.app.model(ModelEvent::Ready {
        name: OWN.into(),
        chat: 0,
        left: 100,
    });
    all.app.setup.network = vec![network()];
    all.app.setup.models_connected();
    all.time(TimeSource::Computer);
    all.app.manager(FromManager::Hardware {
        text: HARDWARE.into(),
        last: true,
    });
    for size in SIZES {
        all.save(&format!("first-{}", size.0), size);
    }
    all.app.settings(SettingsEvent::Saving(Saving::Fails));
    all.save("cannot-save", OLD);
    all.save("cannot-save-small", SMALL);
    all.app.settings(SettingsEvent::Saving(Saving::Done));
}

fn zones(all: &mut Pictures) {
    all.section(Section::Zone, "zone-pc", OLD);
    all.time(TimeSource::Network);
    all.app.setup.open_zones("ber");
    all.save("zone-search", OLD);
    all.app.settings(SettingsEvent::Value {
        name: "zone".into(),
        value: "Europe/Berlin".into(),
    });
    all.section(Section::Zone, "zone", WIDE);
    all.save("zone-small", SMALL);
}

fn own_models(all: &mut Pictures) {
    all.section(Section::Model, "model-alone", OLD);
    let (offers, is_new) = (offers(), true);
    let count = offers.len() as u8;
    all.app.setup.library(LibraryEvent::List { count, is_new });
    for offer in offers {
        all.app.setup.library(LibraryEvent::Offer(offer));
    }
    all.app.setup.library(LibraryEvent::Room(9_000_000_000));
    all.save("model", WIDE);
    all.save("model-usual", USUAL);
    all.app.setup.act(Change::Show(2));
    all.save("model-open", OLD);
    all.save("model-small", SMALL);
    all.app.setup.act(Change::Show(3));
    all.save("model-too-large", WIDE);
    all.app.setup.act(Change::Show(2));
    all.app.setup.act(Change::Load(2));
    all.save("model-question", OLD);
    all.app.setup.act(Change::Agree);
    let done = 1_100_000_000;
    for (name, state) in [
        ("model-loading", ModelState::Loading { done }),
        ("model-waiting", ModelState::Waiting { done }),
        ("model-checking", ModelState::Checking),
        (
            "model-failed",
            ModelState::Failed(LibraryProblem::Unreachable),
        ),
        ("model-clock", ModelState::Failed(LibraryProblem::Clock)),
        ("model-on-stick", ModelState::OnStick),
        ("model-next", ModelState::Next),
    ] {
        all.state(state);
        all.save(name, USUAL);
    }
}

fn other_models(all: &mut Pictures) {
    all.app.setup.run(Call::FindModels(None));
    all.app.setup.models(ModelsEvent::Searched);
    all.lower_end("others-nothing", OLD);
    let long = "mistral-small-3.2-24b-instruct-2506-with-a-long-name";
    for (server, name) in [
        ("192.168.1.30:11434", "gemma3:27b"),
        ("192.168.1.30:11434", "qwen3-coder:30b"),
        ("192.168.1.40:1234", long),
    ] {
        let model = remote(server, name);
        all.app.setup.models(ModelsEvent::Found(model));
    }
    all.app.setup.act(Change::UseModel(2));
    all.save("others-question", OLD);
    all.app.setup.act(Change::Agree);
    all.app.setup.act(Change::UseModel(0));
    all.app.setup.act(Change::Agree);
    let writer = Some(remote("192.168.1.30:11434", "gemma3:27b"));
    all.app.model(ModelEvent::By(writer));
    all.lower_end("others", OLD);
}

/// What a PC with keys asks before everything else.
fn unlock(all: &mut Pictures) {
    let state = |all: &mut Pictures, state| {
        all.app.setup.keys(KeysEvent::State(state));
        all.app.tick(Duration::ZERO);
    };
    state(all, KeysState::Locked);
    for size in [WIDE, USUAL, SMALL, TINY] {
        all.save(&format!("unlock-{}", size.0), size);
    }
    all.type_text("correct horse");
    all.save("unlock-typed", USUAL);
    all.app.window(WindowEvent::Key(Key {
        usage: keys::ENTER,
        ..Key::default()
    }));
    all.save("unlock-opening", USUAL);
    all.app.setup.keys(KeysEvent::WrongPassphrase);
    state(all, KeysState::Locked);
    all.save("unlock-wrong", USUAL);
    all.save("unlock-wrong-small", SMALL);
}

fn cloud_models(all: &mut Pictures) {
    let state = |all: &mut Pictures, state, name: &str| {
        all.app.setup.keys(KeysEvent::State(state));
        all.app.act(Action::OpenKeys);
        all.save(name, OLD);
    };
    state(all, KeysState::NoFile, "keys-no-file");
    let fault = KeyFileFault::Unsupported;
    state(all, KeysState::Unusable(fault), "keys-unusable");
    state(all, KeysState::Open, "keys-no-models");
    state(all, KeysState::Locked, "keys-locked");
    all.app.act(Action::OpenKeys);
    all.save("keys-locked-small", SMALL);
    all.app.act(Action::OpenKeys);
    all.type_text("correct horse");
    all.save("keys-typed", OLD);
    all.app.change(Change::Unlock);
    all.save("keys-opening", OLD);
    let list = |all: &mut Pictures, list, name: &str| {
        all.app.setup.keys(KeysEvent::List(list));
        all.app.setup.keys(KeysEvent::State(KeysState::Open));
        all.save(name, OLD);
    };
    list(all, ModelList::Looking, "keys-looking");
    list(all, ModelList::Ready, "keys-empty-project");
    list(all, ModelList::Looking, "keys-looking-again");
    let failed = ModelList::Failed(ListProblem::Unreachable);
    list(all, failed, "keys-no-list");
    all.app.setup.keys(KeysEvent::List(ModelList::None));
    all.app.setup.keys(KeysEvent::WrongPassphrase);
    all.app.setup.keys(KeysEvent::State(KeysState::Locked));
    all.save("keys-wrong", OLD);
    let flash = cloud(Cloud::Mistral, "mistral-5-flash");
    let models = vec![
        cloud(Cloud::Mistral, "mistral-5-nano"),
        flash.clone(),
        cloud(Cloud::Foundry, "my-deployment"),
        cloud(Cloud::Claude, "claude-opus-5-6"),
    ];
    all.app.setup.keys(KeysEvent::Models(models));
    all.app.setup.keys(KeysEvent::List(ModelList::Ready));
    all.app.setup.keys(KeysEvent::State(KeysState::Open));
    all.save("keys-open", OLD);
    let use_model = |all: &mut Pictures, place: usize| {
        let (index, _) = all.app.setup.models.in_the_cloud()[place];
        all.app.setup.act(Change::UseModel(index));
    };
    use_model(all, 1);
    all.save("cloud-question", OLD);
    all.app.setup.act(Change::Cancel);
    use_model(all, 3);
    all.save("cloud-question-claude", OLD);
    all.app.setup.act(Change::Cancel);
    use_model(all, 1);
    all.app.setup.act(Change::Agree);
    all.app.model(ModelEvent::By(Some(flash)));
    all.save("cloud-chosen", OLD);
    let refused = KeysEvent::Answered {
        cloud: Cloud::Mistral,
        status: 401,
    };
    all.app.setup.keys(refused);
    all.app.act(Action::OpenKeys);
    all.save("cloud-refused", OLD);
    all.app.change(Change::Close);
    all.save("cloud-welcome", USUAL);
    all.app.act(Action::Starter(0));
    all.save("cloud-waiting", USUAL);
    all.answer(ANSWER);
    all.save("cloud-answer", USUAL);
    all.forget();
    let home = remote("192.168.1.30:11434", "gemma3:27b");
    all.app.model(ModelEvent::By(Some(home)));
    all.save("cloud-behind", USUAL);
    all.save("cloud-behind-small", SMALL);
    all.app.model(ModelEvent::By(None));
    all.app.setup.keys(KeysEvent::Models(Vec::new()));
    all.app.setup.keys(KeysEvent::State(KeysState::Locked));
    all.save("cloud-locked", USUAL);
    all.save("cloud-locked-small", SMALL);
    all.save("cloud-locked-tiny", TINY);
    all.app.setup.act(Change::UseThisPc);
}

fn devices(all: &mut Pictures) {
    all.section(Section::Network, "network", OLD);
    let mut state = network();
    state.stage = NetworkStage::RouterSilent;
    state.automatic = false;
    all.app.setup.network = vec![state.clone()];
    all.save("network-fixed", USUAL);
    let mut slow = network();
    slow.hardware_address = Some([0x52, 0x54, 0, 0x12, 0x34, 0x57]);
    slow.address = Some(Address {
        ip: Ipv4Addr::new(10, 0, 0, 7),
        prefix: 24,
    });
    slow.router = Some(Ipv4Addr::new(10, 0, 0, 1));
    (slow.names, slow.speed) = (slow.router, Some(100));
    all.app.setup.network = vec![network(), slow.clone()];
    for size in SIZES {
        all.save(&format!("network-two-{}", size.0), size);
    }
    slow.stage = NetworkStage::NoCable;
    (slow.address, slow.router, slow.names, slow.speed) = (None, None, None, None);
    all.app.setup.network = vec![network(), slow];
    all.save("network-two-one-cable", USUAL);
    state.stage = NetworkStage::NoDriver;
    (state.address, state.router, state.names) = (None, None, None);
    state.speed = None;
    state.problem = Some("gets no answer from its cable port".into());
    all.app.setup.network = vec![state];
    all.save("network-problem", SMALL);
    all.app.setup.network = vec![network()];

    wifi(all);
    all.section(Section::Sharing, "sharing", OLD);
    all.save("sharing-small", SMALL);
    updates(all);
    all.app.manager(FromManager::Unused(Some(UsbDevice {
        place: vec![1, 3, 2],
        vendor: 0x046D,
        product: 0x082D,
        name: "HD Pro Webcam C920".into(),
        classes: vec![0x0E_0100, 0x0E_0200, 0x01_0100],
        ..UsbDevice::default()
    })));
    all.app.manager(FromManager::Unused(Some(UsbDevice {
        place: vec![1, 5],
        vendor: 0x0BDA,
        product: 0x0129,
        name: "Card reader".into(),
        ..UsbDevice::default()
    })));
    all.app.manager(FromManager::Unused(Some(UsbDevice {
        place: vec![0, 2, 0],
        vendor: 0x8086,
        product: 0x3166,
        name: "Wi-Fi card".into(),
        classes: vec![0x02_8000],
        pci: Some(PciRange::default()),
        ..UsbDevice::default()
    })));
    all.app.manager(FromManager::AllUnused);
    all.section(Section::Hardware, "hardware", WIDE);
    all.save("hardware-small", SMALL);
    all.app.settings(SettingsEvent::ReportSaved(true));
    all.save("hardware-saved", OLD);
    all.app.settings(SettingsEvent::OtherKeys(Some(3)));
    all.section(Section::Model, "other-keys", OLD);
    all.app.change(Change::CopyKeys);
    all.save("copy-keys-question", OLD);
    all.save("copy-keys-question-small", SMALL);
    all.app.change(Change::Agree);
    all.app.settings(SettingsEvent::KeysCopied(true));
    all.save("keys-copied", OLD);
    all.section(Section::Place, "place-without-disks", OLD);
    for disk in disks() {
        all.app.settings(SettingsEvent::Disk(disk));
    }
    all.save("place", WIDE);
    all.save("place-old", OLD);
    all.save("place-small", SMALL);
    all.app.change(Change::Install(2));
    all.save("install-question", OLD);
    all.save("install-question-small", SMALL);
    all.save("install-question-tiny", TINY);
    all.app.change(Change::Agree);
    all.app.settings(SettingsEvent::DiskGone { number: 2 });
    let percent = 42;
    all.app.installer(InstallEvent::Progress { percent });
    all.save("installing", OLD);
    all.app.installer(InstallEvent::Done);
    all.save("installed", OLD);
    all.save("installed-small", SMALL);
}

fn keep_password(all: &mut Pictures) {
    let tell = |all: &mut Pictures, keeping, state| {
        all.app.setup.keys(KeysEvent::Keeping(keeping));
        all.app.setup.keys(KeysEvent::State(state));
    };
    all.section(Section::Network, "keep-before", USUAL);
    all.app.change(Change::Cancel);
    tell(all, Keeping::Waiting, KeysState::NoFile);
    for (name, size) in [
        ("keep-new", USUAL),
        ("keep-new-small", SMALL),
        ("keep-new-tiny", TINY),
    ] {
        all.save(name, size);
    }
    all.type_text("not a real one");
    all.save("keep-typed", USUAL);
    tell(all, Keeping::Waiting, KeysState::Locked);
    all.save("keep-locked", OLD);
    all.save("keep-locked-small", SMALL);
    tell(all, Keeping::Failed(KeepProblem::Disk), KeysState::Open);
    all.save("keep-failed", OLD);
    tell(all, Keeping::Saved, KeysState::Open);
    all.save("keep-saved", USUAL);
    tell(all, Keeping::Nothing, KeysState::Unknown);
}

fn wifi(all: &mut Pictures) {
    let network = |name: &str, signal, safety| WifiNetwork {
        name: name.into(),
        signal,
        safety,
        known: false,
    };
    let mut networks = vec![
        network("Lighthouse", -48, Safety::Wpa3),
        network("Harbour", -66, Safety::Wpa2),
        network("Cafe on the corner", -70, Safety::Open),
        network("Old router", -75, Safety::Broken),
        network("Office", -80, Safety::Company),
    ];
    networks[1].known = true;
    let tell = |all: &mut Pictures, state| {
        let looking = false;
        all.app.setup.wifi(WifiEvent::State { state, looking });
    };
    let mut offline = all.app.setup.network.remove(0);
    let online = offline.clone();
    offline.stage = NetworkStage::NoCable;
    offline.speed = None;
    (offline.address, offline.router, offline.names) = (None, None, None);
    let wireless = |card: NetworkCard| NetworkCard {
        wireless: true,
        ..card
    };
    offline.card = offline.card.map(wireless);
    all.app.setup.network = vec![offline.clone()];
    tell(all, WifiState::Idle);
    let last = true;
    all.app.setup.wifi(WifiEvent::Networks { networks, last });
    all.section(Section::Network, "wifi", USUAL);
    all.save("wifi-old", OLD);
    all.save("wifi-small", SMALL);
    all.app.change(Change::ChooseWifi(0));
    all.type_text("not a real one");
    all.save("wifi-password", USUAL);
    for (name, size) in [("wifi-password-small", SMALL), ("wifi-password-tiny", TINY)] {
        all.app.change(Change::ChooseWifi(0));
        all.save(name, size);
        all.app.change(Change::ChooseWifi(0));
        all.save(name, size);
        all.type_text("not a real one");
        all.save(name, size);
    }
    let name = String::from("Lighthouse");
    all.app.change(Change::JoinWifi);
    all.save("wifi-joining", USUAL);
    let problem = WifiProblem::WrongPassword;
    tell(all, WifiState::Failed { name, problem });
    all.save("wifi-wrong", USUAL);
    let name = String::from("Lighthouse");
    let problem = WifiProblem::NoAnswer;
    all.app.change(Change::ChooseWifi(3));
    tell(all, WifiState::Failed { name, problem });
    all.save("wifi-failed", OLD);
    all.app.change(Change::ChooseWifi(2));
    all.save("wifi-open", OLD);
    all.save("wifi-open-small", SMALL);
    all.app.change(Change::Cancel);
    let joined = WifiState::Joined {
        name: "Lighthouse".into(),
        signal: -48,
        safety: Safety::Wpa3,
        for_devices: ForDevices::OnlyWpa3,
    };
    tell(all, joined);
    let card = online.card.map(wireless);
    let speed = Some(25);
    let mut wireless = NetworkState {
        card,
        speed,
        ..online.clone()
    };
    all.app.setup.network = vec![wireless.clone()];
    all.save("wifi-joined", USUAL);
    wireless.address = wireless.address.map(|address| Address {
        ip: Ipv4Addr::new(192, 168, 1, 77),
        ..address
    });
    keep_password(all);
    all.app.setup.network = vec![online.clone(), wireless];
    all.save("wifi-and-cable", OLD);
    let unplugged = NetworkState {
        card: online.card,
        ..offline.clone()
    };
    all.app.setup.network = vec![unplugged, offline];
    tell(all, WifiState::Idle);
    all.save("wifi-no-cable", USUAL);
    all.app.setup.wifi_lost();
    all.app.setup.network = vec![online];
}

fn views(all: &mut Pictures) {
    all.app.act(Action::Build);
    all.save("view-wish", USUAL);
    all.save("view-wish-tiny", TINY);
    all.enter("Everything on one page");
    all.save("view-reading", USUAL);
    let (begin, rest) = VIEW.split_at(VIEW.len() / 2);
    all.write(begin);
    all.save("view-building", USUAL);
    all.answer(rest);
    for size in SIZES.into_iter().chain([TINY]) {
        all.save(&format!("view-{}", size.0), size);
    }
    for page in 1..=4 {
        all.app.window(WindowEvent::Wheel(-7));
        all.save(&format!("view-page-{page}"), USUAL);
    }
    all.save("view-page-small", SMALL);
    all.app.act(Action::ToggleCells);
    all.save("view-cells", USUAL);
    all.app.act(Action::ToggleCells);
    all.app.act(Action::OpenChange);
    all.type_text("More room at the top");
    all.save("view-change", USUAL);
    all.app.act(Action::Send);
    all.write(begin);
    all.save("view-changing", USUAL);
    all.end(End::Stopped);
    all.save("view-failed", USUAL);
    all.save("view-failed-small", SMALL);
    all.app.act(Action::BackToChat);
    all.save("view-cards", USUAL);
    all.save("view-cards-tiny", TINY);
    all.enter("I need a planner for the watering of my garden");
    all.answer(r#"{"view":"none"}"#);
    all.save("view-missing", USUAL);
    all.save("view-missing-tiny", TINY);
    all.enter("I need a tool to split a bill of 86.40 among 4");
    all.answer(r#"{"view":"tip","values":{"bill":86.4,"percent":null,"people":4}}"#);
    all.save("view-ready-made", USUAL);
    all.app.act(Action::BackToChat);
    all.save("view-ready-made-card", USUAL);
    all.forget();
}

/// The line to the model below the views.
fn line(all: &mut Pictures) {
    all.app.act(Action::Build);
    all.enter("Everything on one page");
    all.answer(VIEW);
    for (name, action) in [
        ("made", None),
        ("setup", Some(Action::Open(Section::Hardware))),
        ("devices", Some(Action::OpenDevices)),
    ] {
        if let Some(action) = action {
            all.app.act(action);
        }
        for size in SIZES.into_iter().chain([TINY]) {
            all.save(&format!("line-{name}-{}", size.0), size);
        }
        all.app.act(Action::Write);
        all.type_text("What is this about");
        all.save(&format!("line-{name}-typed"), USUAL);
        all.app.act(Action::Send);
        all.answer(ANSWER);
        for size in SIZES.into_iter().chain([TINY]) {
            all.save(&format!("line-{name}-open-{}", size.0), size);
        }
        all.app.act(Action::ToggleLine);
    }
    all.app.act(Action::OpenView(1));
    all.app.act(Action::ToggleFull);
    all.save("line-full", USUAL);
    all.app.act(Action::ToggleFull);
    all.app.act(Action::ToggleCells);
    all.save("line-menus", USUAL);
    all.app.act(Action::ToggleLine);
    all.save("line-menus-open", USUAL);
    all.app.act(Action::ToggleCells);
    all.forget();
}

fn sharing(all: &mut Pictures) {
    all.app.sharing_connected();
    all.app.setup.network = vec![network()];
    let build = |all: &mut Pictures| {
        all.app.act(Action::Build);
        all.enter("Everything on one page");
        all.answer(VIEW);
        all.app.act(Action::BackToChat);
    };
    build(all);
    for size in SIZES.into_iter().chain([TINY]) {
        all.save(&format!("share-{}", size.0), size);
    }
    all.app.act(Action::ShowPart(0, 0));
    all.save("share-text", USUAL);
    all.save("share-text-tiny", TINY);
    all.app.act(Action::BackToOffers);
    all.app.act(Action::Share);
    all.save("share-asking", USUAL);
    let code = SignIn::Code("WDJB-MJHT".into());
    all.app.sharing(SharingEvent::State(code));
    all.save("share-code", USUAL);
    all.save("share-code-tiny", TINY);
    let (id, number, by) = (1, 123, "ada".into());
    all.app.sharing(SharingEvent::State(SignIn::In));
    all.save("share-sending", USUAL);
    all.app.sharing(SharingEvent::Shared { id, number, by });
    all.save("share-done", USUAL);

    all.app.sharing_lost();
    build(all);
    all.app.sharing_connected();
    build(all);
    all.app.act(Action::ChooseOffer(0));
    all.save("share-several", USUAL);
    all.app.act(Action::Share);
    let problem = SharingProblem::TooLate;
    all.app.sharing(SharingEvent::Failed { id: 2, problem });
    all.save("share-failed", USUAL);
    all.forget();
}

fn parts(all: &mut Pictures) {
    all.app.sharing_connected();
    all.app.setup.network = vec![network()];
    all.app.act(Action::Build);
    all.enter("Build me a Klondike Solitaire");
    all.answer(SOLITAIRE);
    all.save("parts-open", USUAL);
    all.save("parts-open-wide", (1920, 1080));
    all.save("parts-open-tiny", TINY);
    all.app.act(Action::BackToChat);
    for size in SIZES.into_iter().chain([TINY]) {
        all.save(&format!("parts-share-{}", size.0), size);
    }
    all.app.window(WindowEvent::Wheel(-9));
    all.save("parts-share-below", USUAL);
    all.app.act(Action::ShowPart(0, 1));
    all.save("parts-share-element", USUAL);
    all.app.act(Action::BackToOffers);
    all.app.act(Action::ShowPart(0, 2));
    all.save("parts-share-process", USUAL);
    all.forget();
}

/// Two views of the rooms, one of them without a name.
fn keep_rooms(all: &mut Pictures) {
    let app = &mut all.app;
    app.automation_connected();
    app.automation(AutomationEvent::Devices(DevicesState::Active));
    for (data, last) in in_parts(&(1_u32, Net::default())) {
        app.automation(AutomationEvent::Net { data, last });
    }
    for (number, part, name) in [(1, RoomPart::Lamps, "Hall"), (2, RoomPart::Windows, "")] {
        let view = RoomView {
            net: 1,
            only: [part].into(),
            name: name.into(),
            ..RoomView::default()
        };
        app.automation(AutomationEvent::View { number, view });
    }
}

/// The ways out of kiosk mode.
fn kiosk(all: &mut Pictures) {
    let escape = |all: &mut Pictures| {
        all.app.window(WindowEvent::Key(Key {
            usage: keys::ESCAPE,
            ..Key::default()
        }));
    };
    for (state, name) in [
        (KeysState::NoFile, "kiosk-end"),
        (KeysState::Open, "kiosk-end-passphrase"),
    ] {
        all.app.setup.keys(KeysEvent::State(state));
        all.app.setup.show_view(1, Shown::Forced);
        all.save("kiosk", USUAL);
        for _ in 0..3 {
            escape(all);
        }
        for size in [USUAL, SMALL] {
            all.save(&format!("{name}-{}", size.0), size);
        }
        escape(all);
        all.app.setup.show_view(1, Shown::Automatic);
    }
    all.app.setup.keys(KeysEvent::State(KeysState::Unknown));
    all.app.act(Action::BackToChat);
    all.app.act(Action::ShowViews);
}

fn menus(all: &mut Pictures) {
    all.app.act(Action::ShowViews);
    all.save("menus-few", USUAL);
    all.app.act(Action::ToggleCells);
    for (icon, title) in NAMES {
        all.app.act(Action::BackToChat);
        all.forget();
        all.app.act(Action::Build);
        all.enter("Everything on one page");
        let content = r#"[{"text":"Hello"}]"#;
        all.answer(&format!(
            r#"{{"title":"{title}","icon":"{icon}","content":{content}}}"#
        ));
    }
    all.app.act(Action::BackToChat);
    all.forget();
    all.app.act(Action::ShowViews);
    for size in SIZES.into_iter().chain([TINY]) {
        all.save(&format!("menus-{}", size.0), size);
    }
    all.app.act(Action::ToggleCells);
    all.enter("Weather");
    all.app.act(Action::ShowViews);
    all.save("menus-view", USUAL);
    keep_rooms(all);
    all.save("menus-rooms", USUAL);
    kiosk(all);
    all.app.automation_lost();
    all.app.act(Action::OpenDevices);
    all.save("menus-devices", USUAL);
    all.app.act(Action::BackToChat);
}

fn chat(all: &mut Pictures) {
    for size in SIZES {
        all.save(&format!("welcome-{}", size.0), size);
    }
    all.app.model(ModelEvent::By(None));
    all.app.act(Action::Starter(0));
    all.save("reading", USUAL);
    all.answer(ANSWER);
    for size in SIZES {
        all.save(&format!("answer-{}", size.0), size);
    }
    all.enter("I have a German keyboard");
    all.answer(r#"{"name": "set_keyboard", "arguments": {"layout": "german"}}"#);
    assert_eq!(all.app.setup.layout, Layout::German);
    all.enter("Please reboot");
    all.answer(r#"{"name": "restart"}"#);
    all.save("actions", USUAL);
    all.app.act(Action::Cancel);
    for (number, name, what) in [
        (100, String::from("Rain on the roof"), "usual"),
        (101, "A very long evening in the garden ".repeat(7), "long"),
    ] {
        all.app.own_files(OwnFilesEvent::Begin);
        all.app.own_files(OwnFilesEvent::File(OwnFile {
            number,
            folder: "Evening".into(),
            name: format!("{name}.mp3"),
            bytes: 4_000_000,
        }));
        all.app.own_files(OwnFilesEvent::End { is_all: true });
        all.enter("Something calm");
        let arguments = format!(r#"{{"what": "play_song", "name": "{}"}}"#, name.trim());
        all.answer(&format!(
            r#"{{"name": "choose", "arguments": {arguments}}}"#
        ));
        for size in [USUAL, SMALL] {
            all.save(&format!("song-question-{what}-{}", size.0), size);
        }
        all.app.act(Action::Cancel);
    }
    all.enter("what time is it");
    all.save("time", OLD);
    all.app.act(Action::ToggleCells);
    all.save("cells", WIDE);
    all.app.act(Action::SelectCell(7));
    all.save("cells-usb", USUAL);
    all.save("cells-small", SMALL);
    all.app.act(Action::ToggleCells);
    all.enter("set address 192.168.1.50/24 router 192.168.1.1");
    all.save("address-question", SMALL);
    all.app.act(Action::Cancel);
    all.app.act(Action::NewChat);
    all.save("new-chat", SMALL);
    all.app.act(Action::Cancel);
    views(all);
    sharing(all);
    parts(all);
    menus(all);
    line(all);
    let reason = "MODEL.GGU is missing".into();
    all.app.model(ModelEvent::Unavailable(reason));
    all.save("no-model", USUAL);
}

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder"));
    let app = App::at_start();
    let mut all = Pictures {
        app,
        folder,
        chat: 0,
    };
    start(&mut all.app);
    unlock(&mut all);
    all.app = App::new();
    start(&mut all.app);
    first_start(&mut all);
    zones(&mut all);
    own_models(&mut all);
    other_models(&mut all);
    devices(&mut all);
    all.app.change(Change::Finish);
    all.section(Section::Keyboard, "later", OLD);
    all.section(Section::Power, "power", WIDE);
    all.save("power-small", SMALL);
    all.app.change(Change::Run(Call::ShutDown));
    all.save("power-question", OLD);
    all.app.act(Action::Cancel);
    all.app.change(Change::Close);
    music(&mut all);
    own_devices(&mut all);
    workshop(&mut all);
    upcycling::show(&mut all);
    cloud_models(&mut all);
    chat(&mut all);
    other_managers(&mut all);
    screens::show(&all.folder);
    arriving::show(&all.folder);
}

/// Another manager of the unit wants something here.
fn other_managers(all: &mut Pictures) {
    let long = "The computer in the living room";
    for (number, from, order, name) in [
        (1, "Study", PcOrder::Restart, "restart"),
        (2, long, PcOrder::Install, "install"),
        (3, "", PcOrder::Restart, "first"),
    ] {
        let question = RemoteQuestion {
            number,
            from: from.into(),
            wish: RemoteWish::Order(order),
            seconds: Some(60),
        };
        let question = DevicesEvent::RemoteQuestion(Some(question));
        all.app.device(question);
        all.app.tick(Duration::ZERO);
        for size in [USUAL, SMALL, (400, 480), TINY] {
            all.save(&format!("remote-card-{name}-{}", size.0), size);
        }
        all.app.act(Action::Cancel);
    }
    all.app.device(DevicesEvent::Restart {
        number: 4,
        from: long.into(),
        seconds: 5,
    });
    for size in [USUAL, SMALL, (400, 480), TINY] {
        all.save(&format!("remote-restarts-{}", size.0), size);
    }
}

/// The way to a driver for a card reader.
fn workshop(all: &mut Pictures) {
    let device = UsbDevice {
        place: vec![1, 2],
        vendor: 0x08E6,
        product: 0x4433,
        classes: vec![0x0B_0000],
        name: "Gemalto GemPC433".into(),
        endpoints: vec![UsbEndpoint {
            address: 0x82,
            kind: UsbKind::Bulk,
            size: 64,
            interface: 0,
        }],
        ..UsbDevice::default()
    };
    let other = UsbDevice {
        place: vec![1, 4],
        product: 0x3437,
        name: "Gemalto PC Twin Reader".into(),
        ..device.clone()
    };
    all.app.manager(FromManager::Unused(Some(device.clone())));
    all.app.manager(FromManager::Unused(Some(other.clone())));
    all.app.manager(FromManager::AllUnused);
    all.enter("show hardware");
    all.save("workshop-devices", USUAL);
    all.app.change(Change::Build(0));
    let state = |step| {
        WorkshopEvent::State(WorkshopState {
            step,
            device: device.clone(),
            source: 31_000,
            corrections: 3,
        })
    };
    let paper = |paper, text: &str| {
        let (text, first) = (text.into(), true);
        WorkshopEvent::Paper { paper, text, first }
    };
    let guess = "I think this is a reader for chip cards, such as a health card or a signature card. EvolOS could tell when a card is there and read its number. Is that right?";
    let ask = "Put a card into the reader. Does the log show that it is there, and is it gone when you take it out?";
    let steps = [
        ("no-model", Step::Stuck),
        ("guessing", Step::Guessing),
        ("question", Step::Question),
        ("impossible", Step::Impossible),
        ("describing", Step::Describing),
        ("checking", Step::Checking),
        ("writing", Step::Writing),
        ("stuck", Step::Stuck),
        ("runs", Step::Runs),
        ("works", Step::Works),
    ];
    for (name, step) in steps {
        let problem = match name {
            "no-model" => {
                "No strong model answered. Choose one on another computer or in the cloud. A                  small one would only guess."
            }
            "impossible" => {
                "The camera sends its picture with a kind of transfer that EvolOS does not have yet, and there is no place that could show it."
            }
            "stuck" => {
                "The model did not get it right in 3 corrections. The program ended with a mistake. round, line 12: there is no function \"reed\""
            }
            _ => "",
        };
        if step == Step::Guessing {
            let model = remote("192.168.1.30:11434", "qwen3-coder:30b");
            all.app.setup.models.restore(model);
        }
        if step == Step::Writing {
            all.app.workshop(paper(Paper::Description, DESCRIPTION));
        }
        if name == "stuck" {
            let program = include_str!("../../../services/workshop/src/example.js");
            all.app.workshop(paper(Paper::Program, program));
            all.app.workshop(paper(Paper::Review, "Nothing found."));
            let log = "start: the reader has 1 slot
round: a card is there";
            all.app.workshop(paper(Paper::Log, log));
        }
        let question = if step == Step::Runs { ask } else { guess };
        all.app.workshop(paper(Paper::Question, question));
        all.app.workshop(paper(Paper::Problem, problem));
        all.app.workshop(state(step));
        all.save(&format!("workshop-{name}"), USUAL);
        all.save(&format!("workshop-{name}-small"), SMALL);
        all.save(&format!("workshop-{name}-tiny"), TINY);
        match step {
            Step::Question => all.app.change_workshop(WorkshopChange::Yes),
            Step::Runs => all.app.change_workshop(WorkshopChange::Works),
            Step::Works => {
                all.app.change_workshop(WorkshopChange::ShowWork);
                all.save("workshop-work", USUAL);
            }
            _ => {}
        }
    }
    all.app.change_workshop(WorkshopChange::Close);
    all.save("drivers", USUAL);
    share_driver(all, device.ids());
    // The next one takes the workshop, and the first crashes in its own cell.
    all.app.workshop(WorkshopEvent::State(WorkshopState {
        step: Step::Question,
        device: other,
        ..WorkshopState::default()
    }));
    all.app.take_effects();
    let index = 9;
    all.app.manager(FromManager::Cell {
        index,
        cell: CellInfo {
            name: DRIVER_CELLS[0].into(),
            state: CellState::Failed,
            restarts: 0,
            rights: "use the one device that you chose, a network card for the network".into(),
            talks_to: "none".into(),
        },
    });
    all.save("drivers-crashed", USUAL);
    all.save("drivers-crashed-small", SMALL);
    all.save("drivers-crashed-tiny", TINY);
    all.app.change(Change::RemoveDriver(device.ids()));
    all.save("drivers-remove", USUAL);
    all.app.change(Change::Cancel);
    all.app.manager(FromManager::Unused(None));
    all.app.manager(FromManager::AllUnused);
    all.save("drivers-unplugged", USUAL);
    all.app.setup.act(Change::UseThisPc);
    all.app.change(Change::Close);
}

fn share_driver(all: &mut Pictures, ids: DeviceIds) {
    let before = core::mem::replace(&mut all.app.setup.network, vec![network()]);
    all.app.sharing_connected();
    all.save("drivers-kept", USUAL);
    all.app.change(Change::ShareDriver(ids));
    for size in SIZES.into_iter().chain([TINY]) {
        all.save(&format!("share-driver-{}", size.0), size);
    }
    all.app.act(Action::ShowPart(0, 2));
    all.save("share-driver-sources", USUAL);
    all.app.act(Action::BackToOffers);
    all.app.act(Action::Share);
    all.app.sharing(SharingEvent::State(SignIn::In));
    let (id, number, by) = (1, 123, "ada".into());
    all.app.sharing(SharingEvent::Shared { id, number, by });
    all.save("drivers-shared", USUAL);
    all.save("drivers-shared-small", SMALL);
    all.app.sharing_lost();
    all.app.setup.network = before;
}

fn music(all: &mut Pictures) {
    all.app.setup.sound(MixerState {
        outputs: vec!["Built-in sound".into()],
        volume: 60,
        ..MixerState::default()
    });
    all.app.own_files_connected();
    all.section(Section::Parts, "parts", USUAL);
    all.save("parts-small", SMALL);
    all.app.act(Action::OpenChat);
    all.app.act(Action::OpenMusic);
    all.save("part-offer", USUAL);
    all.app.act(Action::Agree);
    all.app.take_effects();
    all.app.own_files(OwnFilesEvent::Begin);
    all.app.own_files(OwnFilesEvent::End { is_all: true });
    all.save("music-none", OLD);
    all.app.own_files(OwnFilesEvent::Begin);
    let songs = [
        "Harbour lights",
        "Slow train",
        "Paper boats",
        "A field in June",
    ];
    let folders = ["Evening", "Live in the garden", "Practice/Piano"];
    let all_songs = folders
        .iter()
        .flat_map(|folder| songs.iter().zip(1..).map(move |it| (folder, it)));
    for (number, (folder, (song, place))) in (1..).zip(all_songs) {
        all.app.own_files(OwnFilesEvent::File(OwnFile {
            number,
            folder: (*folder).into(),
            name: format!("{place:02} {song}.mp3"),
            bytes: 4_000_000,
        }));
    }
    all.app.own_files(OwnFilesEvent::End { is_all: true });
    all.save("music-list", USUAL);
    for usage in [keys::DOWN, keys::DOWN, keys::ENTER] {
        all.app.view();
        let key = Key {
            usage,
            ..Key::default()
        };
        all.app.window(WindowEvent::Key(key));
    }
    all.app.take_effects();
    let state = PlayerState {
        file: Some(2),
        title: "Slow train".into(),
        artist: "The Example Trio".into(),
        position: 83_000,
        length: Some(225_000),
        playing: Playing::Plays,
    };
    all.app.player(state.clone());
    for size in [WIDE, USUAL, OLD, SMALL, TINY] {
        all.save(&format!("music-{}", size.0), size);
    }
    all.app.player(PlayerState {
        playing: Playing::Failed(PlayerProblem::Unreadable),
        ..state
    });
    all.save("music-gone", USUAL);
    all.save("music-gone-small", SMALL);
}

/// A paired device, and the question before something is switched.
/// The heater as a thing, and the card before it is switched on.
fn automation(all: &mut Pictures, device: PublicKey) {
    let id = ThingId {
        owner: [1; 16],
        name: "heater".into(),
    };
    all.app.act(Action::OpenAutomation);
    all.save("automation-missing", OLD);
    all.app.automation_connected();
    all.app
        .automation(AutomationEvent::Devices(DevicesState::Active));
    all.app.automation(AutomationEvent::Thing(Thing {
        measured: None,
        id: id.clone(),
        kind: ThingKind::Output,
        about: "Radiator beside the door".into(),
        harm: Harm::Possible,
        from: "Balcony".into(),
        room: Some("Living room".into()),
        desired: None,
        reported: Some(false),
        changed_elsewhere: None,
        is_reached: true,
        may_switch: true,
    }));
    for size in [USUAL, SMALL, TINY] {
        all.save(&format!("automation-{}", size.0), size);
    }
    all.app.act(Action::ShowViews);
    all.save("automation-menu", OLD);
    all.app.act(Action::OpenAutomation);
    all.app
        .change_thing(ThingChange::Net(evolos_automation_view::net::Step::Things));
    all.save("automation-things", USUAL);
    all.app.change_thing(ThingChange::Switch(1, true));
    all.app.device(DevicesEvent::Question(Some(Question {
        number: 1,
        thing: id,
        device,
        function: "heater".into(),
        on: true,
    })));
    all.app.tick(Duration::ZERO);
    for size in [USUAL, SMALL, (400, 700), TINY] {
        all.save(&format!("automation-card-{}", size.0), size);
    }
    all.app.act(Action::Cancel);
    all.save("automation-declined", OLD);
    all.app.change_thing(ThingChange::Close);
    all.app.automation(AutomationEvent::Sensor(Sensor {
        id: ThingId {
            owner: [9; 16],
            name: "5F:temperature".into(),
        },
        what: "temperature".into(),
        unit: "°C".into(),
        thousandths: Some(-9_000),
        from: "Cellar board".into(),
        room: None,
        is_asked: true,
        what_for: Some(Use::Freezer),
        limit: Some(Limit {
            side: Side::Above,
            at: -12_000,
            well: -14_000,
            lasts: 1200,
        }),
        watched: Watched::Alert {
            since: Duration::ZERO,
        },
        proof: None,
        is_quiet: false,
    }));
    for size in [USUAL, SMALL] {
        all.save(&format!("automation-alert-{}", size.0), size);
    }
    all.app.automation_lost();
}

fn own_devices(all: &mut Pictures) {
    let device = PublicKey([1; 32]);
    all.app.device(DevicesEvent::Device(DeviceInfo {
        key: device,
        kind: DeviceKind::Embedded,
        offers: Offers { functions: true },
        name: "Balcony".into(),
        tags: Tag::read("Room: Living room").into_iter().collect(),
        rights: Rights::ALL,
        is_connected: true,
        is_refused: false,
        address: None,
        last_contact: Some(Duration::ZERO),
        chip: "ESP32-C3".into(),
        firmware: "0.2.0".into(),
        functions: 1,
        standing: evolos_protocol::Standing::Unknown,
        updates: evolos_protocol::Updates::Manual,
        update: evolos_protocol::Update::Nothing,
    }));
    all.app.device(DevicesEvent::Function {
        device,
        index: 0,
        function: FunctionInfo {
            function: Function {
                name: "heater".try_into().expect("a short name"),
                pin: 8,
                kind: Kind::Output {
                    active_low: false,
                    safe: false,
                },
            },
            said: Said {
                about: "Radiator beside the door".into(),
                harm: Harm::Possible,
            },
            on: Some(false),
        },
    });
    for (order, name) in [
        ("turn on the heater", "device-question"),
        ("show devices", "device-list"),
    ] {
        order.chars().for_each(|letter| all.app.write(letter));
        all.app.act(Action::Send);
        all.save(name, OLD);
        all.app.act(Action::Cancel);
    }
    all.app.change_device(evolos_devices_view::Action::Close);
    automation(all, device);
    all.app.device(DevicesEvent::Removed(device));
}
