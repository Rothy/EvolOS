//! The screens of two computers of a unit, at the one who looks and at the one who
//! is seen.

use evolos_chat::{
    app::{Action, App, Effect},
    hosted::Order,
};
use evolos_device::PublicKey;
use evolos_devices_view::Action as DeviceChange;
use evolos_elements::paint::Picture;
use evolos_protocol::{
    Area, Choice, Contact, DevicesEvent, DevicesRequest, FromView, Hand, Hands, Key,
    LEVEL_OF_HANDS, LEVEL_OF_SCREEN, ManagerInfo, PcSays, PcState, RemoteAway, RemoteChoice,
    RemoteEnd, RemoteQuestion, RemoteRefusal, RemoteSession, RemoteWish, TimeEvent, TimeSource,
    ToView, UnitInfo, UpdateState, Visit, What, WindowEvent, keys,
};
use std::{boxed::Box, path::Path, sync::atomic::AtomicU32, time::Duration};

use crate::{Pictures, SMALL, Size, TINY, USUAL, start};

const FIRST: PublicKey = PublicKey([1; 32]);
const KITCHEN: PublicKey = PublicKey([2; 32]);
const STUDY: PublicKey = PublicKey([3; 32]);
const LONG: &str = "The computer in the living room";
const SIZES: [Size; 4] = [USUAL, SMALL, (400, 480), TINY];
/// The evening of 2026-12-30.
const NOW: u64 = 1_798_655_400;

pub fn show(folder: &Path) {
    looks(folder);
    is_seen(folder);
    operates(folder);
    is_operated(folder);
}

fn new(folder: &Path, me: PublicKey) -> Pictures {
    let mut all = Pictures {
        app: App::new(),
        folder: folder.into(),
        chat: 0,
    };
    let app = &mut all.app;
    start(app);
    app.setup.clock.event(TimeEvent::Time {
        started: NOW * 1000,
        source: TimeSource::Network,
    });
    app.devices_connected();
    let managers = [(FIRST, ""), (KITCHEN, "Kitchen"), (STUDY, "Study")];
    let managers = managers.map(|(key, name)| ManagerInfo {
        key,
        name: name.into(),
        is_active: key == FIRST,
        is_me: key == me,
        contact: Contact::Connected,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: key == FIRST,
        can_run_automation: false,
    });
    app.device(DevicesEvent::Unit(Some(UnitInfo {
        name: "Home".into(),
        managers: managers.into(),
    })));
    app.device(DevicesEvent::Remote {
        choice: RemoteChoice::new(Choice::Always, Choice::Always),
        was_asked: true,
        can_save: true,
    });
    app.tick(Duration::from_secs(1));
    all
}

fn save(all: &mut Pictures, name: &str) {
    for size in SIZES {
        all.save(&format!("screen-{name}-{}", size.0), size);
    }
}

/// The person here sees the screen of the kitchen.
fn looks(folder: &Path) {
    let mut all = new(folder, STUDY);
    page_of_kitchen(&mut all, LEVEL_OF_SCREEN);
    save(&mut all, "page");
    let id = calls(&mut all, What::See);
    save(&mut all, "calls");
    is(&mut all, id, RemoteAway::Asks);
    save(&mut all, "asks");
    let busy = RemoteRefusal::Busy(LONG.into());
    is(&mut all, id, RemoteAway::Refused(busy));
    save(&mut all, "busy");
    all.app.act(Action::BackToChat);

    let id = calls(&mut all, What::See);
    is(&mut all, id, RemoteAway::Open(What::See));
    all.app.view_event(0, FromView::RealSize(Some(false)));
    with_picture(&mut all, "open");
    let stopped = RemoteAway::Ended(RemoteEnd::StoppedThere);
    is(&mut all, id, stopped);
    with_picture(&mut all, "ended");
}

/// The same with mouse and keyboard.
fn operates(folder: &Path) {
    let mut all = new(folder, STUDY);
    page_of_kitchen(&mut all, LEVEL_OF_HANDS);
    save(&mut all, "operate-page");
    let id = calls(&mut all, What::Operate);
    is(&mut all, id, RemoteAway::Open(What::Operate));
    all.app.view_event(0, FromView::RealSize(Some(false)));
    with_picture(&mut all, "operate");
    for (hands, name) in [
        (Hands::Slow, "slow"),
        (Hands::HandThere, "hand-there"),
        (Hands::MissedClick, "missed"),
        (Hands::MissedPart, "missed-part"),
    ] {
        all.app.view_event(0, FromView::Hands(hands));
        with_picture(&mut all, &format!("operate-{name}"));
    }
    all.app.act(Action::ToggleFull);
    with_picture(&mut all, "operate-full");
}

/// The study operates this computer.
fn is_operated(folder: &Path) {
    let mut all = new(folder, KITCHEN);
    let begins = |layout: &str| {
        DevicesEvent::Session(RemoteSession {
            with: "Study".into(),
            what: What::Operate,
            layout: layout.into(),
            end: None,
        })
    };
    all.app.device(begins("dvorak"));
    save(&mut all, "operated-other-keys");
    all.app.device(begins("us"));
    all.app.act(Action::Power);
    save(&mut all, "operated-power");
    all.app.act(Action::Cancel);
    all.app.act(Action::Open(evolos_setup::Section::Network));
    save(&mut all, "operated-network");
    all.app.change(evolos_setup::Action::Close);
    all.app
        .device(DevicesEvent::RemoteQuestion(Some(RemoteQuestion {
            number: 1,
            from: LONG.into(),
            wish: RemoteWish::Session(What::Operate),
            seconds: Some(60),
        })));
    all.app.tick(Duration::from_secs(2));
    save(&mut all, "operated-question");
    // From the no to the yes, which only somebody here can say.
    for usage in [keys::TAB, keys::ENTER] {
        all.app.view();
        let scene = all.app.scene_now().number;
        all.app.window(WindowEvent::Far {
            count: 1,
            scene,
            moved: false,
            hand: Hand::Key(Key {
                usage,
                ..Key::default()
            }),
        });
    }
    save(&mut all, "operated-needs-you");
    all.app.device(DevicesEvent::RemoteQuestion(None));
    all.app.act(Action::OpenDevices);
    all.app.change_device(DeviceChange::AskUnit);
    save(&mut all, "operated-unit");
}

fn page_of_kitchen(all: &mut Pictures, level: u8) {
    all.app.act(Action::OpenDevices);
    all.app.change_device(DeviceChange::AskUnit);
    all.app.change_device(DeviceChange::AskManager(KITCHEN));
    all.app.device(DevicesEvent::Pc {
        key: KITCHEN,
        says: Ok(PcSays {
            version: "0.8.0".into(),
            level,
            choice: RemoteChoice::new(Choice::Always, Choice::Always),
            state: Some(PcState {
                update: UpdateState::Newest,
                failed: vec![],
                seconds: 7200,
                comes_back: true,
            }),
        }),
    });
}

/// The number of the session.
fn calls(all: &mut Pictures, what: What) -> u32 {
    all.app.change_device(match what {
        What::See => DeviceChange::SeeScreen,
        What::Operate => DeviceChange::Operate,
    });
    all.app.view();
    let effects = all.app.take_effects().into_iter();
    let mut wishes = effects.filter_map(|effect| match effect {
        Effect::Devices(DevicesRequest::OpenRemote { id, .. }) => Some(id),
        _ => None,
    });
    wishes.next().expect("a wish")
}

fn is(all: &mut Pictures, id: u32, state: RemoteAway) {
    all.app.device(DevicesEvent::Away { id, state });
}

/// The cell of the view draws in the size that it was asked for.
fn with_picture(all: &mut Pictures, name: &str) {
    for size in SIZES {
        let name = format!("screen-{name}-{}", size.0);
        all.save(&name, size);
        let mut asked = None;
        for effect in all.app.take_effects() {
            if let Effect::Cells(Order::Tell { place, message }) = effect
                && let ToView::Size { width, height } = message
            {
                asked = Some((place, width, height));
            }
        }
        if let Some((place, width, height)) = asked {
            all.app.view_memory(place, there(width, height));
            let area = Area {
                x: 0,
                y: 0,
                width,
                height,
            };
            all.app.view_event(
                place,
                FromView::Drawn {
                    width,
                    height,
                    area,
                },
            );
        }
        all.save(&name, size);
    }
}

/// The screen of the other computer, without the scaling that the cell does.
fn there(width: u32, height: u32) -> &'static [AtomicU32] {
    let mut app = App::new();
    start(&mut app);
    app.window(evolos_protocol::WindowEvent::Surface { width, height });
    app.view();
    let items = app.view();
    let mut picture = Picture::new(width as i32, height as i32);
    picture.paint(&items, picture.whole(), &mut app.fonts);
    let pixels = picture.pixels.into_iter().map(AtomicU32::new);
    Box::leak(pixels.collect::<Vec<_>>().into_boxed_slice())
}

/// The study sees the screen of this computer.
fn is_seen(folder: &Path) {
    let mut all = new(folder, KITCHEN);
    all.app
        .device(DevicesEvent::RemoteQuestion(Some(RemoteQuestion {
            number: 1,
            from: LONG.into(),
            wish: RemoteWish::Session(What::See),
            seconds: Some(60),
        })));
    all.app.tick(Duration::from_secs(2));
    save(&mut all, "question");
    all.app.device(DevicesEvent::RemoteQuestion(None));
    all.app.tick(Duration::from_secs(3));
    for (with, name) in [("Study", "bar"), (LONG, "bar-long"), ("", "bar-first")] {
        all.app.device(session(with, None));
        save(&mut all, name);
    }
    all.app.act(Action::Open(evolos_setup::Section::Power));
    save(&mut all, "bar-setup");
    all.app.act(Action::Power);
    save(&mut all, "bar-power");
    all.app.act(Action::Cancel);
    all.app.change(evolos_setup::Action::Close);
    all.app.device(session(LONG, Some(RemoteEnd::StoppedThere)));
    all.app.tick(Duration::from_secs(4));
    save(&mut all, "stopped");
    all.app.act(Action::Cancel);

    all.app.act(Action::OpenDevices);
    all.app.change_device(DeviceChange::AskUnit);
    let ago = [600, 7200, 90_000, 400_000, 2_000_000];
    let visits = ago.map(|ago| Visit {
        began: Some(NOW - ago),
        seconds: Some(ago as u32 / 60),
        who: STUDY,
        name: "Study".into(),
        what: What::See,
        end: Some(RemoteEnd::Closed),
    });
    all.app.device(DevicesEvent::Visits {
        visits: visits.into(),
        last: true,
    });
    save(&mut all, "unit");
    all.app.change_device(DeviceChange::AllVisits);
    save(&mut all, "visits");
    all.app.change_device(DeviceChange::Cancel);
    all.app.change_device(DeviceChange::AskAccess);
    save(&mut all, "access");
}

fn session(with: &str, end: Option<RemoteEnd>) -> DevicesEvent {
    DevicesEvent::Session(RemoteSession {
        with: with.into(),
        what: What::See,
        layout: "us".into(),
        end,
    })
}
