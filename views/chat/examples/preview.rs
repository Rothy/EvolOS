//! Writes pictures of the desktop, to check its look without starting it:
//! `cargo run -p evolos-chat --example preview --target <your PC> -- <folder>`

use evolos_chat::app::{Action, App};
use evolos_elements::paint::Picture;
use evolos_protocol::{
    Address, CellInfo, CellState, Computer, End, FromManager, ModelEvent, NetworkCard,
    NetworkStage, NetworkState, Speed, WindowEvent,
};
use std::{
    net::Ipv4Addr,
    path::{Path, PathBuf},
};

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
        cell("chat", Running, 0, ask, "display, model, network"),
        cell("model", Running, 0, "read the model file", "chat"),
        cell(
            "network",
            Running,
            0,
            "see which network cards exist",
            "chat, virtnet",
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
    app.act(Action::SelectCell(6));
    save(&mut app, &folder, "cells-usb", (1280, 800));
    save(&mut app, &folder, "cells-small", (800, 600));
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
        cell: cell("model", Failed, 5, "read the model file", "chat"),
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
