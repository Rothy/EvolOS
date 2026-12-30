//! Two people at two computers: the real view of the one far away, this cell, and the real
//! display with a simple window. Nothing happens that nobody meant.

use super::*;
use evolos_cell::api::Error;
use evolos_display::{
    canvas::Points,
    stage::{Done, Stage, Viewer},
};
use evolos_protocol::{Hand, Hands, InputEvent, Key, Missed, Screen, WindowEvent, keys};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

const BEGIN: Duration = Duration::from_secs(10);

type Place = (u32, u32);

/// Where letters go: the last click, and all keys since then.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Field {
    /// `None`: of somebody at this computer, or none at all.
    click: Option<Place>,
    keys: Vec<Key>,
}

/// What the person far away believes about it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Belief {
    At(Field),
    /// They have read that something is missing, and have done nothing since.
    Lost,
    /// They have looked where it is.
    Somewhere,
}

#[derive(Clone)]
struct Paper(Rc<RefCell<Vec<u32>>>);

impl Paper {
    fn new() -> Paper {
        Paper(Rc::new(RefCell::new(vec![0; WIDTH * HEIGHT])))
    }
}

impl Points for Paper {
    fn read(&self, start: usize, line: &mut [u32]) {
        line.copy_from_slice(&self.0.borrow()[start..][..line.len()]);
    }

    fn write(&mut self, start: usize, line: &[u32]) {
        self.0.borrow_mut()[start..][..line.len()].copy_from_slice(line);
    }
}

#[derive(Default)]
struct Channel {
    events: VecDeque<ShowEvent>,
    requests: VecDeque<ShowRequest>,
    copy: Option<Paper>,
}

struct Remote(Rc<RefCell<Channel>>);

impl Viewer for Remote {
    type Copy = Paper;

    fn make_copy(&self, _: usize) -> Option<Paper> {
        Some(Paper::new())
    }

    fn give(&mut self, copy: &Paper, screen: Screen) -> Result<(), Error> {
        self.0.borrow_mut().copy = Some(copy.clone());
        let (width, height) = (screen.width, screen.height);
        self.send(&ShowEvent::Screen { width, height })
    }

    fn send(&mut self, event: &ShowEvent) -> Result<(), Error> {
        self.0.borrow_mut().events.push_back(*event);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        Ok(())
    }

    fn is_behind(&self) -> bool {
        self.0.borrow().events.len() > 8
    }

    fn receive(&mut self) -> Result<Option<ShowRequest>, Error> {
        Ok(self.0.borrow_mut().requests.pop_front())
    }
}

/// The program that is operated. The whole window is one button, and each scene has its own
/// color. What the button does is the same in some of them.
#[derive(Default)]
struct Window {
    comes: VecDeque<WindowEvent>,
    scene: u64,
    asks: HashMap<u64, bool>,
    /// Whether somebody far away holds the button, where it began, and on what. `None`: that
    /// press was refused.
    button: Option<(bool, Place, Option<u64>)>,
    /// Where a click far away began, and what it did.
    did: Vec<(Place, u64)>,
    /// The keys that choose something, and what they did.
    chose: Vec<(Key, u64)>,
    here: Vec<Place>,
    /// A click and a key that did something, from wherever, lead to another one.
    field: Field,
    letters: Vec<(Key, Field)>,
}

fn action(scene: u64) -> u64 {
    scene % 3
}

impl Window {
    /// Returns the answer to one from far away.
    fn step(&mut self) -> Option<(u32, Option<Missed>)> {
        match self.comes.pop_front()? {
            WindowEvent::Pointer { x, y, pressed } => {
                match (self.button, pressed) {
                    (None, true) => {
                        self.here.push((x, y));
                        self.field = Field::default();
                        self.button = Some((false, (x, y), None));
                    }
                    (Some((is_far, ..)), _) if is_far => panic!("it ends the click of another"),
                    (Some(_), false) => self.button = None,
                    _ => {}
                }
                None
            }
            WindowEvent::Far {
                count, scene, hand, ..
            } => Some((count, self.far(scene, hand))),
            _ => None,
        }
    }

    fn far(&mut self, scene: u64, hand: Hand) -> Option<Missed> {
        match hand {
            Hand::Pointer { x, y, pressed } => match (self.button, pressed) {
                (None, true) => {
                    let counts = scene != 0 && action(scene) == action(self.scene);
                    let on = counts.then(|| action(scene));
                    self.button = Some((true, (x, y), on));
                    return (!counts).then_some(Missed::Click);
                }
                (Some((is_far, began, on)), false) => {
                    assert!(is_far, "it ends the click of somebody here");
                    self.button = None;
                    // Only what is still there at the end.
                    let did = on.filter(|on| *on == action(self.scene));
                    self.did.extend(did.map(|did| (began, did)));
                    if did.is_none() {
                        return on.map(|_| Missed::Click);
                    }
                    self.field = Field {
                        click: Some(began),
                        keys: Vec::new(),
                    };
                }
                _ => {}
            },
            // It is always in a text.
            Hand::Key(key) if key.is_aimed() && key.usage != keys::SPACE => {
                if scene == 0 || action(scene) != action(self.scene) {
                    return Some(Missed::Key);
                }
                self.chose.push((key, action(scene)));
                self.field.keys.push(key);
            }
            Hand::Key(key) => self.letters.push((key, self.field.clone())),
            Hand::Wheel(_) => {}
            Hand::LetGo => self.button = None,
        }
        None
    }
}

/// They choose something, and look the same again only after a long time.
fn nth_key(number: usize) -> Key {
    let usages = [keys::ENTER, keys::ESCAPE, keys::TAB, keys::DOWN, keys::UP];
    let held = number / usages.len();
    Key {
        usage: usages[number % usages.len()],
        shift: held & 1 != 0,
        control: held & 2 != 0,
        alt: held & 4 != 0,
        alt_graph: held & 8 != 0,
        caps_lock: held & 16 != 0,
    }
}

/// A letter or a space. They look the same again only after a long time as well.
fn nth_letter(number: usize, is_space: bool) -> Key {
    let usage = keys::A + (number / 16 % 26) as u8;
    Key {
        usage: if is_space { keys::SPACE } else { usage },
        shift: number & 1 != 0,
        alt_graph: number & 2 != 0,
        caps_lock: number & 4 != 0,
        // With only one of both, it would be a shortcut.
        control: number & 8 != 0,
        alt: number & 8 != 0,
    }
}

/// A picture in front of the person far away: its scene, and since when. `None`: parts of it
/// are of a newer one, so nobody can say what the person means.
type Front = (Option<u64>, Duration);

struct Both {
    dice: u64,
    now: Duration,
    looking: Looking,
    showing: Showing,
    channel: Rc<RefCell<Channel>>,
    stage: Stage<Paper, Remote>,
    surface: Paper,
    window: Window,
    /// On its way, with the time when it arrives.
    to_shown: VecDeque<(Duration, Vec<u8>)>,
    to_looker: VecDeque<(Duration, Vec<u8>)>,
    delay: u64,
    /// The view far away: its memory, and what the person has in front.
    memory: Vec<u32>,
    is_drawn: bool,
    fronts: Vec<Front>,
    is_visible: bool,
    is_down: bool,
    /// The button went down in the view, and nothing has covered it since.
    is_down_there: bool,
    /// Each press has a place of its own, and what the person means with it.
    presses: Vec<(Place, Option<u64>)>,
    chosen: Vec<(Key, Option<u64>)>,
    /// Before the first picture, there is nothing to click on.
    has_begun: bool,
    belief: Belief,
    /// Since when it stands above the picture that something is missing. `None` also after
    /// they have done something about it.
    news: Option<Duration>,
    wrote: Duration,
    /// The last key of any kind.
    pressed: Duration,
    typed: Vec<(Key, Belief)>,
    is_down_here: bool,
    real_presses: usize,
    said: Vec<Hands>,
}

impl Both {
    fn new(seed: u64) -> Both {
        let surface = Paper::new();
        let screen = Screen {
            width: WIDTH as u32,
            height: HEIGHT as u32,
            stride: WIDTH as u32,
            blue_first: true,
        };
        let mut stage = Stage::new(screen, Paper::new(), surface.clone());
        let channel = Rc::<RefCell<Channel>>::default();
        assert!(stage.begin(Remote(channel.clone()), What::Operate));
        let mut showing = Showing::new(random);
        showing.request(start_to(What::Operate, 7, 1), BEGIN);
        let mut looking = Looking::new(random);
        let (width, height) = (WIDTH as u32, HEIGHT as u32);
        looking.take(ToView::Size { width, height }, BEGIN);
        looking.take(ToView::Visible(true), BEGIN);
        looking.request(start_to(What::Operate, 7, 2), BEGIN);
        Both {
            dice: 0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed),
            now: BEGIN,
            looking,
            showing,
            channel,
            stage,
            surface,
            window: Window::default(),
            to_shown: VecDeque::new(),
            to_looker: VecDeque::new(),
            delay: 5,
            memory: vec![0; WIDTH * HEIGHT],
            is_drawn: false,
            fronts: Vec::new(),
            is_visible: true,
            is_down: false,
            is_down_there: false,
            presses: Vec::new(),
            chosen: Vec::new(),
            has_begun: false,
            belief: Belief::At(Field::default()),
            news: None,
            wrote: Duration::ZERO,
            pressed: Duration::ZERO,
            typed: Vec::new(),
            is_down_here: false,
            real_presses: 0,
            said: Vec::new(),
        }
    }

    fn below(&mut self, end: u64) -> u64 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        (self.dice >> 20) % end
    }

    /// Less than this many milliseconds.
    fn wait(&mut self, most: u64) {
        let time = self.below(most);
        self.now += at(time);
    }

    /// Another scene is on the screen that is shown.
    fn change(&mut self) {
        self.window.scene += 1;
        let number = self.window.scene;
        let asks = self.below(3) == 0;
        self.window.asks.insert(number, asks);
        self.surface.0.borrow_mut().fill(number as u32);
        self.stage.next_scene(Scene { number, asks });
        self.stage.show(whole());
    }

    /// What the person far away means at this moment, by what they really had in front.
    fn meant(&self) -> Option<u64> {
        let is_old_enough = |(scene, since): &&Front| {
            let asks = scene.is_some_and(|scene| self.window.asks[&scene]);
            let time = if asks { 500 } else { 100 };
            self.now >= *since + at(time)
        };
        let meant = self.fronts.iter().rfind(is_old_enough);
        meant.and_then(|(scene, _)| scene.map(action))
    }

    fn point(&mut self, (x, y): Place, pressed: bool) {
        let (x, y) = (x as i32, y as i32);
        self.looking
            .take(ToView::Pointer { x, y, pressed }, self.now);
    }

    fn cover(&mut self, is_covered: bool) {
        if is_covered {
            // In the order of the chat.
            self.looking.take(ToView::Leave, self.now);
            self.looking.take(ToView::Visible(false), self.now);
            self.fronts.clear();
            let is_held = core::mem::take(&mut self.is_down_there);
            // What is held now is let go, and that is no click.
            if is_held && let Some((_, meant)) = self.presses.last_mut() {
                *meant = None;
            }
        } else {
            self.looking.take(ToView::Visible(true), self.now);
        }
        self.is_visible = !is_covered;
    }

    fn real(&mut self, event: InputEvent) {
        for done in self.stage.event(1, event, self.now) {
            self.tell_far();
            match done {
                Done::Window(event) => self.window.comes.push_back(event),
                Done::Stopped => panic!("nobody clicks on the sign"),
            }
        }
    }

    fn tell_far(&mut self) {
        while let Some(event) = self.stage.next_far(self.now) {
            self.window.comes.push_back(event);
        }
    }

    fn answer(&mut self) {
        if let Some((count, missed)) = self.window.step() {
            self.stage.took(count, missed);
            self.tell_far();
        }
    }

    /// The three cells do what there is to do.
    fn round(&mut self) {
        self.looking.draw(&mut self.memory, self.now);
        while let Some(bytes) = self.looking.next_bytes(self.now) {
            self.to_shown.push_back((self.now + at(self.delay), bytes));
        }
        while let Some(message) = self.looking.viewer.next_message() {
            match message {
                FromView::Drawn { .. } => self.is_drawn = true,
                FromView::Hands(hands) => self.reads(hands),
                _ => {}
            }
        }
        let has_come = |(time, _): &mut (Duration, Vec<u8>)| *time <= self.now;
        while let Some((_, bytes)) = self.to_shown.pop_front_if(has_come) {
            self.showing.arrived(&bytes, self.now);
        }
        while let Some((_, bytes)) = self.to_looker.pop_front_if(has_come) {
            self.looking.arrived(&bytes, self.now);
        }
        let channel = self.channel.clone();
        loop {
            let event = channel.borrow_mut().events.pop_front();
            let Some(event) = event else { break };
            self.showing.show(event, self.now);
        }
        let copy = channel.borrow().copy.clone().unwrap();
        let read = |start: usize, line: &mut [u32]| copy.read(start, line);
        while let Some(request) = self.showing.next_request(self.now, read) {
            channel.borrow_mut().requests.push_back(request);
        }
        loop {
            match self.showing.next(self.now, read) {
                Next::Bytes(bytes) => {
                    self.to_looker.push_back((self.now + at(self.delay), bytes));
                }
                Next::Again => {}
                Next::Nothing => break,
            }
        }
        self.stage.serve_viewer(self.now);
        self.tell_far();
        self.stage.show_pointer();
    }

    fn reads(&mut self, hands: Hands) {
        let is_hole = hands == Hands::MissedPart && self.said.last() == Some(&Hands::Slow);
        let is_missing = matches!(
            hands,
            Hands::MissedClick | Hands::MissedKey | Hands::MissedPart
        );
        self.news = (is_missing && !is_hole).then_some(self.now);
        self.said.push(hands);
    }

    /// Whoever writes on does not look above the picture, also not while somebody there
    /// clicks elsewhere.
    fn looks_up(&mut self) {
        let is_calm = self.now >= self.pressed + at(1000);
        let has_stopped = is_calm && self.now >= self.wrote + at(2000);
        self.pressed = self.now;
        let is_read = |since: Duration| self.now >= since + at(1000);
        if has_stopped && self.news.is_some_and(is_read) {
            self.belief = Belief::Lost;
        }
    }

    /// The person reads what stands above the picture.
    fn stop(&mut self) {
        for _ in 0..25 {
            self.now += at(100);
            self.round();
            self.shown();
            self.answer();
        }
    }

    /// The program far away has the picture on its screen now.
    fn shown(&mut self) {
        if !core::mem::take(&mut self.is_drawn) {
            return;
        }
        self.looking.take(ToView::Shown, self.now);
        let scene = self.color_there();
        let is_new = self.fronts.last().is_none_or(|last| last.0 != scene);
        if self.is_visible && is_new && scene != Some(0) {
            self.fronts.push((scene, self.now));
            self.has_begun = true;
        }
    }

    /// The scene in the window of the one far away. Only the pointer can be above it, and its
    /// colors are far from those of all scenes.
    fn color_there(&self) -> Option<u64> {
        let is_pointer = |point: u32| point > 0x10_0000;
        let mut all = self.memory.iter().filter(|point| !is_pointer(**point));
        let scene = *all.next().unwrap();
        all.all(|point| *point == scene).then_some(scene.into())
    }

    /// One thing that somebody does, or time that passes.
    fn step(&mut self) {
        // In the middle, away from the sign, and never the same place twice. The next one is
        // not beside it, or both could be one double click.
        let number = self.presses.len() as u32;
        let own = (20 + number * 37 % 200, 20 + number / 200);
        let other = (20 + self.below(200) as u32, 100 + self.below(40) as u32);
        match self.below(40) {
            0..6 => {
                self.is_down = !self.is_down;
                self.is_down_there = self.is_down && self.is_visible;
                if self.is_down_there {
                    let meant = self.meant();
                    self.presses.push((own, meant));
                    if self.has_begun {
                        self.news = None;
                        self.belief = Belief::At(Field {
                            click: Some(own),
                            keys: Vec::new(),
                        });
                    }
                }
                let place = if self.is_down { own } else { other };
                self.point(place, self.is_down);
            }
            6..10 => self.point(other, self.is_down),
            10..13 if self.is_visible => {
                let has_space = self.below(26) < 12;
                self.looks_up();
                self.wrote = self.now;
                for is_space in [false, has_space, false] {
                    let key = nth_letter(self.typed.len(), is_space);
                    self.typed.push((key, self.belief.clone()));
                    self.looking
                        .take(ToView::Key { key, letter: None }, self.now);
                }
            }
            27 | 28 if self.is_visible => {
                let key = nth_key(self.chosen.len());
                let meant = self.meant();
                self.chosen.push((key, meant));
                self.looks_up();
                match &mut self.belief {
                    _ if !self.has_begun => {}
                    Belief::At(field) => field.keys.push(key),
                    belief => {
                        *belief = Belief::Somewhere;
                        self.news = None;
                    }
                }
                self.looking
                    .take(ToView::Key { key, letter: None }, self.now);
            }
            13 => self.looking.take(ToView::Wheel(1), self.now),
            14 if self.below(6) == 0 => self.cover(self.is_visible),
            15 | 16 => self.change(),
            17 if self.below(12) == 0 => {
                self.is_down_here = !self.is_down_here;
                self.real_presses += usize::from(self.is_down_here);
                self.real(InputEvent::Button {
                    button: 0,
                    pressed: self.is_down_here,
                });
            }
            18 => {
                let mut step = || self.below(7) as i16 - 3;
                let (x, y) = (step(), step());
                self.real(InputEvent::Move { x, y });
            }
            19 if self.below(8) == 0 => {
                self.delay = [1, 5, 40, 300, 900][self.below(5) as usize];
            }
            20..26 => self.wait(250),
            26 if self.below(20) == 0 => self.now += at(1200),
            29 if self.news.is_some() => self.stop(),
            _ => self.wait(20),
        }
        self.round();
        if self.below(3) > 0 {
            self.shown();
        }
        if self.below(3) > 0 {
            self.answer();
        }
    }

    /// Everybody waits until nothing happens any more.
    fn calm_down(&mut self) {
        self.cover(false);
        if self.is_down {
            self.is_down = false;
            self.point((20, 20), false);
        }
        if self.is_down_here {
            self.is_down_here = false;
            let pressed = false;
            self.real(InputEvent::Button { button: 0, pressed });
        }
        for _ in 0..2000 {
            self.now += at(10);
            self.round();
            self.shown();
            self.answer();
        }
    }
}

#[test]
fn whatever_two_people_do_nothing_happens_that_nobody_meant() {
    let (mut clicks, mut chose, mut refused, mut letters) = (0, 0, 0, 0);
    // The last one clicks on a picture with parts of two scenes.
    for seed in (1..=80).chain([3708]) {
        let mut both = Both::new(seed);
        both.change();
        for _ in 0..1500 {
            both.step();
        }
        both.calm_down();
        assert_eq!(
            both.showing.next_event(false, both.now),
            Some(SessionEvent::Works)
        );
        let end = both.showing.next_event(false, both.now);
        assert_eq!(end, None, "{seed}: the session goes on");

        let mut presses = both.presses.iter();
        for (place, did) in &both.window.did {
            let press = presses.find(|(own, _)| own == place);
            let (_, meant) = press.expect("in their order, and none of them twice");
            assert_eq!(*meant, Some(*did), "{seed}: {place:?}");
        }
        let mut chosen = both.chosen.iter();
        for (key, did) in &both.window.chose {
            let (_, meant) = chosen.find(|(own, _)| own == key).expect("in their order");
            assert_eq!(*meant, Some(*did), "{seed}: {key:?}");
        }
        chose += both.window.chose.len();
        clicks += both.window.did.len();
        refused += both
            .said
            .iter()
            .filter(|it| **it == Hands::MissedClick)
            .count();
        let mut typed = both.typed.iter();
        for (key, field) in &both.window.letters {
            let (_, meant) = typed.find(|(own, _)| own == key).expect("in their order");
            match meant {
                Belief::At(meant) => assert_eq!(meant, field, "{seed}: {key:?}"),
                Belief::Lost => panic!("{seed}: {key:?} is for no field"),
                Belief::Somewhere => {}
            }
        }
        letters += both.window.letters.len();

        assert_eq!(both.window.here.len(), both.real_presses, "{seed}");
        assert_eq!(both.window.button, None, "{seed}: nothing stays down");
        let last = both.said.last();
        let is_calm = !matches!(last, Some(Hands::Slow | Hands::HandThere));
        assert!(is_calm, "{seed}: {last:?}");
        assert_eq!(both.color_there(), Some(both.window.scene));

        // And now it works, at the first click.
        both.point((210, 150), true);
        both.point((210, 150), false);
        for _ in 0..200 {
            both.now += at(10);
            both.round();
            both.answer();
        }
        let did = action(both.window.scene);
        assert_eq!(both.window.did.last(), Some(&((210, 150), did)), "{seed}");
        assert_eq!(both.said.last().unwrap_or(&Hands::Fine), &Hands::Fine);
    }
    let all = [clicks, chose, refused, letters];
    let is_enough = all
        .iter()
        .zip([300, 300, 100, 1000])
        .all(|(one, least)| *one > least);
    assert!(is_enough, "{all:?}");
}

/// The connection is good, and the picture there changes all the time, but not what the
/// person clicks at. Every letter arrives, in the field for which it was typed.
#[test]
fn fast_typing_loses_nothing_while_the_picture_changes() {
    for delay in [1, 5, 20] {
        let mut both = Both::new(delay);
        both.change();
        both.delay = delay;
        both.calm_down();
        let mut field = Field::default();
        for step in 0..3000 {
            if step % 4 == 0 {
                // Another scene with the same button.
                both.window.scene += 2;
                both.change();
            }
            let number = both.typed.len() + both.chosen.len();
            if step % 5 == 0 && step < 2000 {
                let (event, key) = if number % 60 == 31 {
                    let place = (20 + number as u32 / 60, 50);
                    both.presses.push((place, None));
                    both.point(place, true);
                    both.point(place, false);
                    field = Field {
                        click: Some(place),
                        keys: Vec::new(),
                    };
                    (nth_letter(both.typed.len(), false), None)
                } else if number % 7 == 6 {
                    // Right after a letter.
                    let key = Key {
                        usage: keys::TAB,
                        ..nth_key(both.chosen.len())
                    };
                    field.keys.push(key);
                    (key, Some(key))
                } else {
                    (nth_letter(both.typed.len(), number % 7 == 3), None)
                };
                match key {
                    Some(key) => both.chosen.push((key, None)),
                    None => both.typed.push((event, Belief::At(field.clone()))),
                }
                let (key, letter) = (event, None);
                both.looking.take(ToView::Key { key, letter }, both.now);
            }
            // A key each 50 ms.
            both.now += at(10);
            both.round();
            both.shown();
            both.answer();
        }
        let news = both.said.iter().filter(|it| **it != Hands::Fine);
        assert_eq!(news.count(), 0, "{:?}", both.said);
        let typed = both.typed.iter().map(|(key, belief)| match belief {
            Belief::At(field) => (*key, field.clone()),
            _ => panic!("everything counts"),
        });
        let typed: Vec<_> = typed.collect();
        for (one, other) in typed.iter().zip(&both.window.letters) {
            assert_eq!(one, other, "{delay}");
        }
        assert_eq!(typed.len(), both.window.letters.len());
        assert!(both.typed.len() > 300 && both.window.did.len() > 5);
    }
}

/// The line breaks at each moment of a click, and of what the person does around it.
#[test]
fn a_line_that_breaks_presses_nothing() {
    for moment in 0..60 {
        let mut both = Both::new(3);
        both.change();
        both.calm_down();
        both.delay = 20;
        for step in 0..60 {
            if step == moment {
                both.showing.line_is_gone(both.now);
                both.looking.line_is_gone(both.now);
                both.to_shown.clear();
                both.to_looker.clear();
            }
            match step {
                5 => both.point((50, 50), true),
                15 => both.point((60, 50), true),
                25 => both.point((60, 50), false),
                _ => {}
            }
            both.now += at(5);
            both.round();
            both.answer();
        }
        // The cell ends, and its channel with it.
        let ended = both.showing.next_event(false, both.now);
        assert_eq!(ended, Some(SessionEvent::Works));
        let channel = Rc::default();
        assert!(both.stage.begin(Remote(channel), What::See));
        both.tell_far();
        while !both.window.comes.is_empty() {
            both.answer();
        }
        assert_eq!(both.window.button, None, "{moment}");
        // Released after 125 ms, and 20 ms on its way.
        let is_done = !both.window.did.is_empty();
        assert!(is_done == (moment >= 30), "{moment}: only a whole click");
    }
}
