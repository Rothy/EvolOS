//! Whole computers in one home: the chat with its views, and the cell `devices` with
//! its rules and calls. The people use the same keys as `tests/qemu/remote.py`,
//! `tests/qemu/sees.py` and `tests/qemu/operates.py`, so a new button on the way shows here
//! first.

mod operates;
mod screens;
mod sees;

use std::{
    collections::{BTreeMap, VecDeque},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    vec::Vec,
};

use super::*;
use crate::{
    app::tests::{started, write},
    automation::tests::texts,
};
use evolos_devices::{Center, Effect as Outcome};
use evolos_fake_device::random;
use evolos_protocol::{
    Announcement, CellInfo, ConnectionEvent, DeviceListRequest, FIRST_ACCEPTED, FromManager, Key,
    Saving, UNIT_PORT, UnitConnectionEvent as Event, UnitConnectionRequest as Request, WindowEvent,
    keys,
};

use screens::Screens;

const STEP: Duration = Duration::from_millis(250);
const TAB: (u8, bool) = (keys::TAB, false);
const BACK: (u8, bool) = (keys::TAB, true);
const ENTER: (u8, bool) = (keys::ENTER, false);
const ESCAPE: (u8, bool) = (keys::ESCAPE, false);

struct Computer {
    app: App,
    center: Center,
    is_on: bool,
    /// When it started. Its clock begins there.
    since: Duration,
    /// The chat does nothing any more.
    hangs: bool,
    announced: Option<Announcement>,
    listens: bool,
    /// Who has the other end of a connection, and with which number.
    lines: BTreeMap<u32, (usize, u32)>,
    accepted: u32,
    unit_file: Vec<u8>,
    saving: Vec<u8>,
    log: Vec<String>,
    /// Somebody asked the manager of the cells for it.
    restarts: usize,
    /// And so many of them with mouse or keyboard from another computer.
    restarts_from_afar: usize,
    /// What Setup wanted from the cells that nobody plays here.
    asked: Vec<evolos_setup::Effect>,
    screens: Screens,
    /// Its cell `remote` does nothing any more.
    remote_hangs: bool,
}

struct Home {
    all: Vec<Computer>,
    now: Duration,
    waiting: VecDeque<(usize, Outcome)>,
    /// The chat of the next one that starts does nothing.
    hangs_next: bool,
    /// Nothing gets from one computer to another one, and nobody hears of it.
    is_cut: bool,
    /// What leaves this computer in a session waits, and where it goes.
    is_late: Option<usize>,
    on_the_way: Vec<(usize, u32, Vec<u8>)>,
}

fn address(at: usize) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(192, 168, 76, 15 + at as u8))
}

fn computer(list: &[u8], unit_file: Vec<u8>, since: Duration) -> Computer {
    let mut center = Center::new(random);
    assert_eq!(center.loaded(list, true), Ok(true));
    assert_eq!(center.automation_loaded(&[], true), Ok(true));
    assert_eq!(center.unit_loaded(&unit_file, true), Ok(true));
    center.set_version("0.6.0".into());
    Computer {
        app: started(),
        center,
        is_on: true,
        since,
        hangs: false,
        announced: None,
        listens: false,
        lines: BTreeMap::new(),
        accepted: FIRST_ACCEPTED,
        unit_file,
        saving: Vec::new(),
        log: Vec::new(),
        restarts: 0,
        restarts_from_afar: 0,
        asked: Vec::new(),
        screens: Screens::new(),
        remote_hangs: false,
    }
}

impl Home {
    fn new(count: usize) -> Home {
        let now = Duration::ZERO;
        let mut home = Home {
            all: (0..count).map(|_| computer(&[], Vec::new(), now)).collect(),
            now,
            waiting: VecDeque::new(),
            hangs_next: false,
            is_cut: false,
            is_late: None,
            on_the_way: Vec::new(),
        };
        (0..count).for_each(|at| home.start(at));
        home.pass(1);
        home
    }

    /// On the clock of this computer.
    fn clock(&self, at: usize) -> Duration {
        self.now - self.all[at].since
    }

    fn start(&mut self, at: usize) {
        let now = self.clock(at);
        let one = &mut self.all[at];
        one.app.devices_connected();
        let mut effects = one.center.chat_connected(now);
        effects.extend(one.center.units_connected(now));
        self.follow(at, effects);
    }

    fn follow(&mut self, at: usize, effects: Vec<Outcome>) {
        let effects = effects.into_iter().map(|effect| (at, effect));
        self.waiting.extend(effects);
    }

    fn pass(&mut self, seconds: u64) {
        let end = self.now + Duration::from_secs(seconds);
        while self.now < end {
            self.now += STEP;
            self.turn();
        }
    }

    /// Every cell runs once, and what follows from it arrives.
    fn turn(&mut self) {
        for at in 0..self.all.len() {
            let now = self.clock(at);
            let one = &mut self.all[at];
            if !one.is_on {
                continue;
            }
            if !one.hangs {
                one.app.tick(now);
                self.draw(at);
                let one = &mut self.all[at];
                one.app.view();
                one.app.window(WindowEvent::Shown);
            }
            let one = &mut self.all[at];
            let effects = one.center.go_on(now);
            self.follow(at, effects);
            self.save(at);
        }
        self.settle();
    }

    /// Until nobody has anything to say.
    fn settle(&mut self) {
        loop {
            while let Some((at, effect)) = self.waiting.pop_front() {
                match effect {
                    Outcome::Chat(event) if self.all[at].hangs => drop(event),
                    Outcome::Chat(event) => self.all[at].app.device(event),
                    Outcome::Log(line) => self.all[at].log.push(line),
                    Outcome::Restart => self.all[at].restarts += 1,
                    Outcome::Units(request) => self.network(at, request),
                    Outcome::Note(_) | Outcome::Network(_) => {}
                    Outcome::Keys(_) => unreachable!("no device moves here"),
                }
            }
            let mut is_new = false;
            for at in 0..self.all.len() {
                if !self.all[at].hangs {
                    self.serve_chat(at);
                }
                is_new |= self.serve_devices(at);
                is_new |= self.run_display(at);
                is_new |= self.run_small(at);
            }
            if self.waiting.is_empty() && !is_new {
                break;
            }
        }
    }

    fn serve_chat(&mut self, at: usize) {
        for effect in self.all[at].app.take_effects() {
            match effect {
                Effect::Devices(request) => {
                    let now = self.clock(at);
                    let effects = self.all[at].center.chat(request, now);
                    self.follow(at, effects);
                }
                Effect::Manager(ToManager::RestartFromAfar) => {
                    self.all[at].restarts += 1;
                    self.all[at].restarts_from_afar += 1;
                }
                Effect::Manager(ToManager::Restart) => self.all[at].restarts += 1,
                Effect::Cells(order) => self.order(at, order),
                Effect::Setup(request) => self.all[at].asked.push(request),
                _ => {}
            }
        }
    }

    fn save(&mut self, at: usize) {
        let one = &mut self.all[at];
        while let Some(request) = one.center.next_save() {
            if let DeviceListRequest::SaveUnit { data, last } = request {
                one.saving.extend(data);
                if last {
                    one.unit_file = core::mem::take(&mut one.saving);
                    one.center.unit_saved(Saving::Done);
                }
            }
        }
    }

    fn tell(&mut self, at: usize, event: Event) {
        let now = self.clock(at);
        let effects = self.all[at].center.units(event, now);
        self.follow(at, effects);
    }

    fn network(&mut self, at: usize, request: Request) {
        match request {
            Request::Announce(unit) => self.all[at].announced = unit,
            Request::Listen(listens) => self.all[at].listens = listens,
            Request::Find => {
                for other in (0..self.all.len()).filter(|other| *other != at) {
                    let one = &self.all[other];
                    if let Some(unit) = one.announced.clone().filter(|_| one.is_on) {
                        let place = SocketAddr::new(address(other), UNIT_PORT);
                        self.tell(at, Event::Found { unit, at: place });
                    }
                }
                self.tell(at, Event::Searched);
            }
            Request::Open { id, to } => {
                let all = 0..self.all.len();
                let other = all.filter(|_| !self.is_cut).find(|other| {
                    let one = &self.all[*other];
                    address(*other) == to.ip() && one.is_on && one.listens
                });
                let Some(other) = other else {
                    return self.tell(at, Event::Connection(ConnectionEvent::Closed { id }));
                };
                let there = self.all[other].accepted;
                self.all[other].accepted += 1;
                self.all[at].lines.insert(id, (other, there));
                self.all[other].lines.insert(there, (at, id));
                let from = address(at);
                let came = Event::CameFrom {
                    id: there,
                    at: from,
                };
                self.tell(other, came);
                let opened = |id| Event::Connection(ConnectionEvent::Opened { id });
                self.tell(other, opened(there));
                self.tell(at, opened(id));
            }
            Request::Send { id, data } => {
                let end = self.all[at].lines.get(&id).filter(|_| !self.is_cut);
                if let Some(&(other, id)) = end {
                    assert!(!self.is_passed(other, id), "a small cell reads this");
                    self.tell(other, Event::Connection(ConnectionEvent::Data { id, data }));
                }
            }
            Request::Close { id } => {
                if let Some((other, id)) = self.all[at].lines.remove(&id) {
                    self.all[other].lines.remove(&id);
                    self.tell(other, Event::Connection(ConnectionEvent::Closed { id }));
                }
            }
            Request::Pass { id } => self.hand_over(at, id),
        }
    }

    fn switch_off(&mut self, at: usize) {
        self.all[at].is_on = false;
        for (_, (other, id)) in core::mem::take(&mut self.all[at].lines) {
            self.all[other].lines.remove(&id);
            self.tell(other, Event::Connection(ConnectionEvent::Closed { id }));
        }
        self.settle();
    }

    /// With what is on its stick.
    fn switch_on(&mut self, at: usize) {
        let old = &mut self.all[at];
        let list = old.center.devices.save();
        let file = core::mem::take(&mut old.unit_file);
        self.all[at] = computer(&list, file, self.now);
        self.all[at].hangs = core::mem::take(&mut self.hangs_next);
        self.start(at);
        self.pass(20);
    }

    fn press(&mut self, at: usize, all: &[(u8, bool)]) {
        for &(usage, shift) in all {
            let app = &mut self.all[at].app;
            app.view();
            app.window(WindowEvent::Key(Key {
                usage,
                shift,
                ..Key::default()
            }));
            self.settle();
            self.pass(1);
        }
    }

    fn write(&mut self, at: usize, text: &str) {
        write(&mut self.all[at].app, text);
        self.settle();
        self.pass(1);
    }

    fn sees(&mut self, at: usize) -> String {
        let all = texts(&mut self.all[at].app).join(" ");
        all.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[track_caller]
    fn assert_sees(&mut self, at: usize, expected: &str) {
        let text = self.sees(at);
        assert!(text.contains(expected), "{expected:?} is not in {text:?}");
    }

    #[track_caller]
    fn assert_logged(&mut self, at: usize, expected: &str) {
        let log = core::mem::take(&mut self.all[at].log);
        assert!(log.iter().any(|line| line == expected), "{log:?}");
    }
}

/// Whether a text on the screen is exactly this.
fn is_shown_in(app: &mut App, text: &str) -> bool {
    texts(app).iter().any(|one| one.trim() == text)
}

/// What a person does, as in `tests/qemu/units.py` and `tests/qemu/remote.py`.
impl Home {
    fn start_unit(&mut self, at: usize) {
        self.write(at, "start a unit\n");
        self.write(at, "home\n");
        self.press(at, &[ESCAPE]);
        self.write(at, "show unit\n");
        self.assert_sees(at, "The unit home");
    }

    /// The unit is open on the first one.
    fn let_in(&mut self, other: usize, name: &str) {
        self.press(0, &[BACK, BACK, ENTER]);
        self.write(0, name);
        self.press(0, &[ENTER]);
        self.write(other, "join a unit\n");
        self.press(other, &[BACK, ENTER]);
        self.assert_sees(0, "Compare");
        for at in [0, other] {
            self.press(at, &[TAB, ENTER]);
        }
    }

    fn allow_always(&mut self, at: usize) {
        self.assert_sees(at, "What may the other computers of home do here?");
        // The third answer to the first question, and then the last button.
        self.press(at, &[TAB, TAB, TAB, ENTER, BACK, BACK, BACK, ENTER]);
        self.assert_sees(at, "The unit home");
        let always = "Operate this computer Always See this screen Always";
        self.assert_sees(at, always);
    }

    /// Everybody has said always, and the unit is open everywhere.
    fn together(count: usize) -> Home {
        let mut home = Home::new(count);
        home.start_unit(0);
        for (at, name) in ["kitchen", "attic"].into_iter().enumerate().take(count - 1) {
            home.let_in(at + 1, name);
            if at == 0 {
                home.allow_always(0);
            }
            home.allow_always(at + 1);
        }
        home
    }

    /// Selects this computer in the open unit. The last one in the list is one step
    /// away from the buttons below it.
    fn open_page(&mut self, at: usize, steps: usize) {
        self.press(at, &[BACK].repeat(steps));
        self.press(at, &[ENTER]);
        self.pass(1);
        self.assert_logged(
            at,
            "remote: another computer has version 0.6.0, failed cells: 0",
        );
    }

    /// On the open page. The button for the screen comes first, or the one for mouse and
    /// keyboard before it, if the versions of both can do that.
    fn select_screen(&mut self, at: usize) {
        self.assert_sees(at, "See the screen");
        if is_shown_in(&mut self.all[at].app, "Operate") {
            self.press(at, &[TAB]);
        }
        self.press(at, &[TAB]);
    }

    /// The next one looks for a new version.
    fn select_restart(&mut self, at: usize) {
        self.select_screen(at);
        self.press(at, &[TAB, TAB]);
    }

    /// The unit is open here, and at the other one the page of this computer, with
    /// Restart selected.
    fn refuse(&mut self, at: usize, other: usize) {
        // What others may do here is the last button before the others.
        self.press(at, &[BACK, ENTER]);
        self.assert_sees(at, "What may the other computers of home do here?");
        // Past the last button to the first answer, and back to that button.
        self.press(at, &[TAB, TAB, ENTER, BACK]);
        // The page has just asked again, and does so only every ten seconds.
        let before = self.sees(other);
        let end = self.now + Duration::from_secs(90);
        while self.sees(other) == before {
            assert!(self.now < end, "the page asks again and again");
            self.now += STEP;
            self.turn();
        }
        self.press(at, &[ENTER]);
        self.assert_sees(other, "Restart");
        self.press(other, &[ENTER]);
        self.assert_logged(other, "remote: refused: Never");
        self.assert_logged(at, "remote: refused: Never");
        self.assert_sees(other, "This computer allows no access.");
    }
}

fn cell(name: &str, state: CellState) -> FromManager {
    FromManager::Cell {
        index: 3,
        cell: CellInfo {
            name: name.into(),
            state,
            restarts: 0,
            rights: "none".into(),
            talks_to: "none".into(),
        },
    }
}

#[test]
fn everybody_restarts_everybody_with_a_few_keys() {
    let mut home = Home::together(3);
    // Up over what others may do here, letting somebody in, and the attic.
    home.open_page(0, 4);
    home.assert_sees(0, "Version 0.6.0, running for");
    home.assert_sees(0, "All parts work.");
    // A part fails there, and the open page says so.
    home.all[1].app.manager(cell("automate", CellState::Failed));
    home.pass(11);
    let line = "remote: another computer has version 0.6.0, failed cells: 1";
    home.assert_logged(0, line);
    home.assert_sees(0, "One part does not work: Automation.");

    home.select_restart(0);
    home.press(0, &[ENTER]);
    home.assert_logged(0, "remote: Restart was accepted");
    home.assert_sees(0, "kitchen restarts.");
    home.assert_logged(1, "remote: agreed to Restart");
    home.assert_sees(
        1,
        "The EvolOS that started the unit restarts this computer in",
    );
    assert_eq!(home.all[1].restarts, 0);
    home.pass(10);
    assert_eq!(home.all[1].restarts, 1, "by its chat");
    home.switch_off(1);
    home.pass(20);
    home.assert_sees(0, "kitchen restarts.");
    home.switch_on(1);
    // The page goes on by itself.
    home.assert_sees(0, "All parts work.");

    // The other direction. Nobody is asked again after the start.
    home.write(1, "show unit\n");
    home.open_page(1, 3);
    home.select_restart(1);
    home.press(1, &[ENTER]);
    home.assert_logged(1, "remote: Restart was accepted");
    home.assert_logged(0, "remote: agreed to Restart");
    home.assert_sees(0, "kitchen restarts this computer in");
    home.pass(10);
    assert_eq!(home.all[0].restarts, 1);
    home.switch_off(0);

    // The third one does it without the first one.
    home.open_page(2, 2);
    home.select_restart(2);
    home.press(2, &[ENTER]);
    home.assert_logged(2, "remote: Restart was accepted");
    home.assert_sees(1, "attic restarts this computer in");
    home.pass(10);
    assert_eq!(home.all[1].restarts, 1);
    home.switch_off(1);
    home.pass(20);
    home.hangs_next = true;
    home.switch_on(1);

    // Now its chat hangs. The buttons were gone, so nothing is selected.
    home.assert_sees(2, "This computer does not say how it is.");
    home.select_restart(2);
    home.press(2, &[ENTER]);
    home.assert_logged(2, "remote: Restart was accepted");
    home.pass(6);
    assert_eq!(home.all[1].restarts, 1);
    home.switch_off(1);
    home.pass(20);
    home.switch_on(1);
    home.assert_sees(2, "All parts work.");

    // And once more, until its person has chosen never.
    home.select_restart(2);
    home.write(1, "show unit\n");
    home.refuse(1, 2);
}

/// The most important case: nobody is there, and the chat does nothing since the start.
#[test]
fn a_computer_whose_chat_hangs_restarts_too() {
    let mut home = Home::together(2);
    home.open_page(0, 3);
    home.switch_off(1);
    home.hangs_next = true;
    home.switch_on(1);
    let line = "remote: another computer has version 0.6.0, failed cells: unknown";
    home.assert_logged(0, line);
    home.assert_sees(0, "Version 0.6.0. This computer does not say how it is.");
    home.select_restart(0);
    home.press(0, &[ENTER]);
    home.assert_logged(0, "remote: Restart was accepted");
    home.pass(6);
    assert_eq!(home.all[1].restarts, 1);
    let line = "remote: the chat does not answer, so this computer restarts without it";
    home.assert_logged(1, line);
}

/// It has said that all is well, and then it hangs.
#[test]
fn a_page_does_not_repeat_what_a_chat_said_before_it_hung() {
    let mut home = Home::together(2);
    home.open_page(0, 3);
    home.assert_sees(0, "All parts work.");
    home.all[1].hangs = true;
    home.pass(16);
    let silent = "Version 0.6.0. This computer does not say how it is.";
    home.assert_sees(0, silent);
    // The page is opened after that.
    home.press(0, &[ESCAPE, ESCAPE]);
    home.write(0, "show unit\n");
    home.press(0, &[BACK, BACK, BACK, ENTER]);
    home.pass(1);
    home.assert_sees(0, silent);
    home.select_restart(0);
    home.press(0, &[ENTER]);
    home.assert_logged(0, "remote: Restart was accepted");
    home.pass(6);
    assert_eq!(home.all[1].restarts, 1);
}

#[test]
fn never_means_never_also_for_a_page_that_is_open() {
    let mut home = Home::together(3);
    home.open_page(2, 2);
    home.select_restart(2);
    home.refuse(1, 2);
    home.pass(11);
    assert!(
        !home.sees(2).contains("Restart"),
        "there is no button any more"
    );
    assert_eq!(home.all[1].restarts, 0);
}

/// Whoever closes the question has chosen never.
#[test]
fn closing_the_question_leads_back_to_the_unit() {
    let mut home = Home::new(2);
    home.start_unit(0);
    home.let_in(1, "kitchen");
    for at in [0, 1] {
        home.assert_sees(at, "What may the other computers of home do here?");
        home.press(at, &[ESCAPE]);
        home.assert_sees(at, "The unit home");
        home.assert_sees(at, "Operate this computer Never See this screen Never");
        // As before the question: the dialog, and then the list.
        home.press(at, &[ESCAPE, ESCAPE]);
        assert!(!home.sees(at).contains("home"), "the chat");
    }
}
