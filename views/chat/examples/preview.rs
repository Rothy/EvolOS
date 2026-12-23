//! Writes pictures of the desktop, to check its look without starting it:
//! `cargo run -p evolos-chat --example preview --target <your PC> -- <folder>`

use evolos_chat::app::{Action, App};
use evolos_elements::paint::Picture;
use evolos_protocol::{
    CellInfo, CellState, Computer, End, FromManager, ModelEvent, Speed, WindowEvent,
};
use std::path::{Path, PathBuf};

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
    let device = "USB controllers, device memory (can reach all memory, no IOMMU yet)";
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
        cell("ps2", NotNeeded, 0, "keyboard ports", "display"),
        cell("usb", Running, 1, device, "display"),
        cell("chat", Running, 0, ask, "display, model"),
        cell("model", Running, 0, "read the model file", "chat"),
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
    app.act(Action::ToggleCells);
    save(&mut app, &folder, "cells", (1920, 1080));
    app.act(Action::SelectCell(2));
    save(&mut app, &folder, "cells-usb", (1280, 800));
    save(&mut app, &folder, "cells-small", (800, 600));
    app.act(Action::ToggleCells);
    app.manager(FromManager::Cell {
        index: 4,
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
