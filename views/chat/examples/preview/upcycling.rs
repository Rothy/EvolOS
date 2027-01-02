//! The way of an old gateway to its second life.

use evolos_analysis_view::Action;
use evolos_chat::app::Effect;
use evolos_device::Voltage;
use evolos_protocol::{
    AnalysisEvent, AnalysisState, AnalysisStep, Board, BoardProblem, BoardStep, Cloud,
    DevicesEvent, DevicesRequest, Effort, Finding, FromManager, Plugged, PluggedState,
    ProbeProblem, Probed, RemoteModel, Server, Way,
};

use crate::{Pictures, SMALL, TINY, USUAL, WIDE};

const NOTES: &str = "The board carries a Murata Type 1GC (photo, proven). According to its data \
sheet, the chip inside is a CYW43907 with a Cortex-R4 and 2 MB of memory (murata.com, likely). \
The radio for the lamps is an EFR32MG1P (photo, proven).";

pub fn show(all: &mut Pictures) {
    all.app.sharing_connected();
    all.enter("upcycle my gateway");
    all.save("upcycling-no-model", USUAL);
    all.app.setup.models.restore(RemoteModel {
        server: Server::Cloud(Cloud::Claude),
        name: "claude-sonnet-5-6".into(),
    });
    save(all, "start");
    all.app.change_analysis(Action::Begin);

    go_to(all, AnalysisStep::Thinking, "gateway");
    save(all, "searching");
    say(
        all,
        "I have a good lead. Your photos show whether I am right.",
    );
    let task = "Take a photo of the board from above, so that the silver box in the middle is \
                sharp. It is about as large as a stamp.";
    all.app.analysis(AnalysisEvent::Task(task.into()));
    find(all, [true, false, false]);
    note(all);
    photos(all);
    go_to(all, AnalysisStep::Photo, "IKEA gateway for lamps");
    save(all, "photo");
    all.app.change_analysis(Action::Show(1));
    go_to(all, AnalysisStep::Thinking, "IKEA gateway for lamps");
    save(all, "looking");

    say(
        all,
        "It is the one I thought of. Everything that matters works on its own.",
    );
    find(all, [true, true, true]);
    note(all);
    let ways = [
        (
            "Center for your lamps",
            "EvolOS uses it over the network as it is, and your lamps stay connected.",
            Effort::Hour,
        ),
        (
            "Smart with a small helper",
            "A small controller in front of it switches and measures.",
            Effort::Weekend,
        ),
        (
            "EvolOS on the device itself",
            "It becomes independent of its maker. Nobody has done this yet, so we go first.",
            Effort::Project,
        ),
    ];
    for (index, (title, text, effort)) in (0..).zip(ways) {
        let (title, text) = (title.into(), text.into());
        let way = Way {
            title,
            text,
            effort,
        };
        all.app.analysis(AnalysisEvent::Way { index, way });
    }
    go_to(all, AnalysisStep::Choice, "IKEA gateway for lamps");
    save(all, "choice");

    say(all, "A good choice. We begin with the network.");
    let task = "Connect the gateway to your router with its cable, and plug it in. It is ready as \
                soon as the light in the middle stays on.";
    all.app.analysis(AnalysisEvent::Task(task.into()));
    find(all, [true, true, true]);
    note(all);
    go_to(all, AnalysisStep::Task, "IKEA gateway for lamps");
    save(all, "task");
    all.app.change_analysis(Action::Details);
    save(all, "details");
    all.app.change_analysis(Action::Details);
    say(
        all,
        "Good, that is clear now. Next we look for the right contacts.",
    );
    let task = "Which of these do you have: a multimeter, a fine soldering iron, a USB serial \
                adapter?";
    all.app.analysis(AnalysisEvent::Task(task.into()));
    find(all, [true, true, true]);
    note(all);
    go_to(all, AnalysisStep::Question, "IKEA gateway for lamps");
    save(all, "question");
    all.app.change_analysis(Action::Share);
    save(all, "share");
    all.app.act(evolos_chat::app::Action::Cancel);
    connect(all);
    measure(all);
    say(all, "Your gateway works again, and it belongs to you.");
    go_to(all, AnalysisStep::End, "IKEA gateway for lamps");
    save(all, "end");
    let problem = "The model did not answer.";
    all.app.analysis(AnalysisEvent::Problem(problem.into()));
    go_to(all, AnalysisStep::Failed, "IKEA gateway for lamps");
    save(all, "failed");
    all.app.change_analysis(Action::Close);
    // The page is from before the PC started.
    go_to(all, AnalysisStep::Empty, "");
    let task = "Connect the small socket on the back to this PC with a USB cable.";
    all.app.analysis(AnalysisEvent::Task(task.into()));
    go_to(all, AnalysisStep::Usb, "IKEA gateway for lamps");
    all.app.act(evolos_chat::app::Action::OpenUpcycling);
    save(all, "usb-settles");
    all.app.change_analysis(Action::Close);
}

/// What the old device says about itself at USB.
fn connect(all: &mut Pictures) {
    say(
        all,
        "It has a socket for USB. Maybe it tells us more there.",
    );
    let task = "Connect the small socket on the back to this PC with a USB cable. Hold the button \
                next to it while you plug it in.";
    all.app.analysis(AnalysisEvent::Task(task.into()));
    find(all, [true, true, false]);
    note(all);
    report(all, "");
    go_to(all, AnalysisStep::Usb, "IKEA gateway for lamps");
    save(all, "usb-wait");
    report(
        all,
        "Other device: USB download gadget, 0525:a4a5, class ff0000, USB 1-3\n",
    );
    save(all, "usb");
}

fn report(all: &mut Pictures, device: &str) {
    let text = format!(
        "EvolOS hardware report 1\n\nThis PC\nModel: Book 5\n\nNo driver yet\n{device}\n\
         With a driver\nKeyboard: Typing, 046d:c31c, class 030101, USB 1-1, used as keyboard\n"
    );
    all.app.manager(FromManager::Hardware { text, last: true });
}

/// The helper at USB measures and listens.
fn measure(all: &mut Pictures) {
    say(all, "You are close. Now we find out where it talks.");
    let task = "Hold the black wire to the metal around the network socket. Then touch the third \
                contact from the left with the measuring wire.";
    all.app.analysis(AnalysisEvent::Task(task.into()));
    find(all, [true, true, true]);
    note(all);
    go_to(all, AnalysisStep::Measure, "IKEA gateway for lamps");
    save(all, "no-helper");
    let mut board = Board {
        chip: "ESP32-C3".into(),
        is_supported: true,
        id: None,
        memory: Some(4 << 20),
        is_locked: false,
        is_encrypted: false,
        has_firmware: Some(true),
        firmware: "Arduino program".into(),
    };
    plug(all, 4, PluggedState::Board(board.clone()));
    save(all, "make-helper");
    all.app.change_analysis(Action::MakeHelper);
    let effects = all.app.take_effects().into_iter();
    let ids = effects.filter_map(|effect| match effect {
        Effect::Devices(DevicesRequest::Install { id, .. }) => Some(id),
        _ => None,
    });
    for id in ids {
        let step = BoardStep::Writing { percent: 42 };
        all.app.device(DevicesEvent::Installing { id, step });
        save(all, "making-helper");
        let step = BoardStep::Failed(BoardProblem::Unplugged);
        all.app.device(DevicesEvent::Installing { id, step });
        board.has_firmware = Some(false);
        plug(all, 4, PluggedState::Board(board.clone()));
        save(all, "helper-unplugged");
    }
    for (port, name) in [(4, "Probe"), (5, "Lamp")] {
        let state = PluggedState::Embedded {
            name: name.into(),
            chip: "ESP32-C3".into(),
            firmware: "0.9.0".into(),
            id: [port as u8; 6],
        };
        plug(all, port, state);
    }
    save(all, "measure-wait");
    let id = probe(all);
    let (low, mean, high) = (593, 595, 597);
    let probed = Probed::Voltage(Voltage { low, mean, high });
    all.app.device(DevicesEvent::Probed { id, probed });
    save(all, "measure");

    say(all, "3.3 V, that fits. We listen to this contact.");
    let task = "Leave the black wire where it is. Touch the same contact with the listening wire.";
    all.app.analysis(AnalysisEvent::Task(task.into()));
    find(all, [true, true, true]);
    note(all);
    go_to(all, AnalysisStep::Listen, "IKEA gateway for lamps");
    save(all, "listen-wait");
    let id = probe(all);
    let text = "Boot 1.4.2\nflash ok, 2 images\nstart image 1\nradio ready\nnetwork: waiting \
                for the cable\n";
    let probed = Probed::Heard {
        speed: 115_200,
        text: text.into(),
        is_unclear: false,
    };
    all.app.device(DevicesEvent::Probed { id, probed });
    save(all, "listen");
    let probed = Probed::Failed(ProbeProblem::Silent);
    all.app.device(DevicesEvent::Probed { id, probed });
    save(all, "helper-silent");
}

fn plug(all: &mut Pictures, port: u32, state: PluggedState) {
    let name = "USB".into();
    let plugged = Plugged { port, name, state };
    all.app.device(DevicesEvent::Plugged(plugged));
}

/// The number of the last order to the helper.
fn probe(all: &mut Pictures) -> u32 {
    let orders = all.app.take_effects().into_iter();
    let mut ids = orders.filter_map(|effect| match effect {
        Effect::Devices(DevicesRequest::Probe { id, .. }) => Some(id),
        _ => None,
    });
    ids.next_back().expect("the helper has to begin")
}

fn save(all: &mut Pictures, name: &str) {
    for (end, size) in [
        ("", USUAL),
        ("-small", SMALL),
        ("-tiny", TINY),
        ("-wide", WIDE),
    ] {
        all.save(&format!("upcycling-{name}{end}"), size);
    }
}

fn go_to(all: &mut Pictures, step: AnalysisStep, name: &str) {
    all.app.analysis(AnalysisEvent::State(AnalysisState {
        step,
        name: name.into(),
        ..AnalysisState::default()
    }));
}

/// It begins a new answer.
fn say(all: &mut Pictures, text: &str) {
    all.app.analysis(AnalysisEvent::Said(text.into()));
}

fn find(all: &mut Pictures, confirmed: [bool; 3]) {
    let parts = ["The right case", "The main chip", "The radio for the lamps"];
    for (index, (text, is_confirmed)) in (0..).zip(parts.into_iter().zip(confirmed)) {
        let text = text.into();
        let finding = Finding { text, is_confirmed };
        all.app.analysis(AnalysisEvent::Finding { index, finding });
    }
}

fn note(all: &mut Pictures) {
    let (text, first) = (NOTES.into(), true);
    all.app.analysis(AnalysisEvent::Notes { text, first });
}

/// Colors take the place of real photos.
fn photos(all: &mut Pictures) {
    for index in 0..7_u8 {
        let (width, height) = if index == 2 { (168, 126) } else { (126, 168) };
        all.app.analysis(AnalysisEvent::Photo {
            index,
            name: format!("IMG_{}.JPG", 5340 + u32::from(index)),
            width,
            height,
        });
        let pixels = (0..height).flat_map(|y| {
            (0..width).flat_map(move |x| [40 + (y / 2) as u8, 60 + index * 20, 50 + (x / 2) as u8])
        });
        let data = pixels.collect();
        all.app.analysis(AnalysisEvent::Pixels { index, data });
    }
    all.app.analysis(AnalysisEvent::AllPhotos(7));
}
