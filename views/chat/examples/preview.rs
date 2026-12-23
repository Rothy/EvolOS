//! Writes pictures of the desktop, to check its look without starting it:
//! `cargo run -p evolos-chat --example preview --target <your PC> -- <folder>`

use evolos_actions::Call;
use evolos_chat::app::{Action, App};
use evolos_elements::paint::Picture;
use evolos_protocol::{
    Address, CellInfo, CellState, Computer, End, FromManager, ModelEvent, ModelsEvent, NetworkCard,
    NetworkStage, NetworkState, RemoteModel, SettingsEvent, Speed, WindowEvent,
};
use std::{
    net::Ipv4Addr,
    path::{Path, PathBuf},
};

const HARDWARE: &str = "EvolOS hardware report 1

This PC
EvolOS: 0.2.0
Model: Example, Book 5
Processor: Example Processor 3.00 GHz, 4 cores
Memory: 8064 MB
Screen: 1920 x 1080
Firmware: UEFI 2.5, Example
Secure Boot: off

No driver yet
NVMe disk: Samsung, 144d:a808, class 010802, revision 00, subsystem 144d:a801, PCI 01:00.0
Sound: Intel, 8086:a348, class 040300, revision 10, subsystem 1462:7b98, PCI 00:1f.3
Webcam: HD Pro Webcam C920, 046d:082d, class 0e0100 0e0200 010100, USB 1-3.2

With a driver
USB controller: Intel, 8086:a36d, class 0c0330, revision 10, PCI 00:14.0, driver usb
Input device: USB Keyboard, 046d:c31c, class 030101, USB 1-4, used as keyboard
";

const ANSWER: &str = "An operating system is the **first program** that runs on a PC. It shares \
the machine between all other programs:\n\n1. It gives each program its own memory.\n2. It \
decides who may use the processor.\n3. It talks to the devices, for example with a `driver`.\n\n\
```\nlet cell = spawner.spawn(\"chat\");\ncell.kill();\n```\n\nWithout it, every program would \
have to do all of this alone.";

fn save(app: &mut App, folder: &Path, name: &str, size: (u32, u32)) {
    let (width, height) = size;
    app.window(WindowEvent::Surface { width, height });
    app.view();
    let items = app.view();
    let mut picture = Picture::new(width as i32, height as i32);
    picture.paint(&items, picture.whole(), &mut app.fonts);
    let mut data = format!("P6 {width} {height} 255\n").into_bytes();
    for pixel in picture.pixels {
        data.extend_from_slice(&pixel.to_be_bytes()[1..]);
    }
    std::fs::write(folder.join(format!("{name}.ppm")), data).expect("the picture");
}

fn cell(name: &str, state: CellState, restarts: u32, rights: &str, talks_to: &str) -> CellInfo {
    CellInfo {
        name: name.into(),
        state,
        restarts,
        rights: rights.into(),
        talks_to: talks_to.into(),
    }
}

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder"));
    let mut app = App::new();
    let device = "PCI devices, device memory (can reach all memory, no IOMMU yet)";
    let ask = "see the list of cells, ask to end cells and to switch off";
    use CellState::{Failed, NotNeeded, Running};
    let cells = [
        cell(
            "display",
            Running,
            0,
            "draw on the screen",
            "ps2, usb, chat",
        ),
        cell("chat", Running, 0, ask, "display, picker, network"),
        cell("model", Running, 0, "read the model file", "picker"),
        cell("picker", Running, 0, "nothing", "chat, model, network"),
        cell(
            "network",
            Running,
            0,
            "see which network cards exist",
            "chat, picker, virtnet",
        ),
        cell("ps2", NotNeeded, 0, "keyboard ports", "display"),
        cell("virtnet", Running, 0, device, "network"),
        cell("usb", Running, 1, device, "display"),
    ];
    for (index, cell) in cells.into_iter().enumerate() {
        let index = index as u8;
        app.manager(FromManager::Cell { index, cell });
    }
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
    app.model_connected();
    app.model(ModelEvent::Loading(40));
    save(&mut app, &folder, "loading", (800, 600));
    app.model(ModelEvent::Ready {
        name: "Qwen3-1.7B".into(),
        chat: 0,
        left: 100,
    });
    save(&mut app, &folder, "welcome", (1920, 1080));
    app.act(Action::Starter(0));
    save(&mut app, &folder, "reading", (1280, 800));
    let chat = 0;
    let text = ANSWER.into();
    app.model(ModelEvent::Text { chat, text });
    app.model(ModelEvent::Done {
        chat,
        end: End::Finished,
        left: 90,
        speed: Speed {
            tokens: 130,
            milliseconds: 12_400,
        },
    });
    save(&mut app, &folder, "answer", (1280, 800));
    for (order, call) in [
        (
            "I have a German keyboard",
            r#"{"name": "set_keyboard", "arguments": {"layout": "german"}}"#,
        ),
        ("Please reboot", r#"{"name": "restart"}"#),
    ] {
        for letter in order.chars() {
            app.write(letter);
        }
        app.act(Action::Send);
        let text = call.into();
        app.model(ModelEvent::Text { chat, text });
        app.model(ModelEvent::Done {
            chat,
            end: End::Finished,
            left: 80,
            speed: Speed {
                tokens: 13,
                milliseconds: 1_300,
            },
        });
    }
    save(&mut app, &folder, "actions", (1280, 800));
    app.act(Action::Cancel);
    app.act(Action::ToggleCells);
    save(&mut app, &folder, "cells", (1920, 1080));
    app.act(Action::SelectCell(7));
    save(&mut app, &folder, "cells-usb", (1280, 800));
    save(&mut app, &folder, "cells-small", (800, 600));
    app.act(Action::Run(Call::ShowHardware));
    app.manager(FromManager::Hardware {
        text: HARDWARE.into(),
        last: true,
    });
    save(&mut app, &folder, "hardware-unsaved", (1920, 1080));
    app.settings(SettingsEvent::ReportSaved(true));
    save(&mut app, &folder, "hardware", (1920, 1080));
    save(&mut app, &folder, "hardware-small", (800, 600));
    let mut state = NetworkState {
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
        problem: None,
    };
    app.network(state.clone());
    app.models_connected();
    app.act(Action::ToggleModels);
    save(&mut app, &folder, "models-empty", (1280, 800));
    let search = Action::Run(Call::FindModels(None));
    app.act(search);
    app.models(ModelsEvent::Searched);
    save(&mut app, &folder, "models-nothing", (1280, 800));
    app.act(search);
    for (server, name) in [
        ("192.168.1.30:11434", "gemma3:27b"),
        ("192.168.1.30:11434", "qwen3-coder:30b"),
        (
            "192.168.1.40:1234",
            "mistral-small-3.2-24b-instruct-2506-with-a-long-name",
        ),
    ] {
        let server = server.parse().expect("an address");
        let name = name.into();
        app.models(ModelsEvent::Found(RemoteModel { server, name }));
    }
    save(&mut app, &folder, "models-searching", (1280, 800));
    app.models(ModelsEvent::Searched);
    app.act(Action::UseModel(2));
    save(&mut app, &folder, "models-question", (1280, 800));
    app.act(Action::AllowModel(2));
    app.act(Action::AllowModel(0));
    let writer = Some(RemoteModel {
        server: "192.168.1.30:11434".parse().expect("an address"),
        name: "gemma3:27b".into(),
    });
    app.model(ModelEvent::By(writer));
    save(&mut app, &folder, "models", (1920, 1080));
    save(&mut app, &folder, "models-small", (800, 600));
    app.act(Action::ToggleModels);
    app.act(Action::ForgetChat);
    app.model(ModelEvent::Ready {
        name: "Qwen3-1.7B".into(),
        chat: 1,
        left: 100,
    });
    save(&mut app, &folder, "models-welcome", (1280, 800));
    app.act(Action::Starter(0));
    app.model(ModelEvent::Text {
        chat: 1,
        text: ANSWER.into(),
    });
    app.model(ModelEvent::Done {
        chat: 1,
        end: End::Interrupted,
        left: 90,
        speed: Speed {
            tokens: 130,
            milliseconds: 2_900,
        },
    });
    save(&mut app, &folder, "models-answer", (800, 600));
    app.act(Action::UseThisPc);
    app.model(ModelEvent::By(None));
    app.act(Action::ToggleNetwork);
    save(&mut app, &folder, "network", (1920, 1080));
    state.stage = NetworkStage::RouterSilent;
    state.automatic = false;
    app.network(state.clone());
    save(&mut app, &folder, "network-fixed", (1280, 800));
    state.stage = NetworkStage::NoAddress;
    (state.address, state.router, state.names) = (None, None, None);
    app.network(state.clone());
    save(&mut app, &folder, "network-small", (800, 600));
    state.stage = NetworkStage::NoDriver;
    state.problem = Some("gets no answer from its cable port".into());
    app.network(state);
    save(&mut app, &folder, "network-problem", (1280, 800));
    app.act(Action::ToggleNetwork);
    for letter in "set address 192.168.1.50/24 router 192.168.1.1".chars() {
        app.write(letter);
    }
    app.act(Action::Send);
    save(&mut app, &folder, "network-question", (800, 600));
    app.act(Action::Cancel);
    app.manager(FromManager::Cell {
        index: 2,
        cell: cell("model", Failed, 5, "read the model file", "picker"),
    });
    app.act(Action::Power);
    save(&mut app, &folder, "power", (800, 600));
    app.act(Action::Cancel);
    app.act(Action::NewChat);
    save(&mut app, &folder, "new-chat", (800, 600));
    app.act(Action::ForgetChat);
    let reason = "MODEL.NRM is not on the stick".into();
    app.model(ModelEvent::Unavailable(reason));
    save(&mut app, &folder, "no-model", (1280, 800));
}
