//! A view in its own cell, as the program with the window sees it. What comes
//! from the cell can be anything.

mod elements;
#[cfg(test)]
pub(crate) mod guests;
mod places;
mod words;

use alloc::{string::String, vec::Vec};
use core::{sync::atomic::AtomicU32, time::Duration};
use evolos_elements::{
    paint::{Item, Rect, Shape},
    pixels::Pixels,
};
use evolos_protocol::{Area, FromView, Key, MAX_TEXT, MAX_VIEW, ToView, ViewKind, keys, parts};

use crate::{app::input::NOWHERE, kept::one_line};
use elements::Elements;
pub use places::Order;
pub(crate) use places::Places;
use words::Words;

const MAX_TITLE: usize = 200;
const LONGEST_DESCRIPTION: usize = 1 << 20;
/// Between two questions whether the view still works.
const SEEN: Duration = Duration::from_secs(1);
const HIDDEN: Duration = Duration::from_secs(30);
/// Then the view has no more say in what the keys do.
const SILENT: Duration = Duration::from_secs(1);
/// Then it ends.
const HUNG: Duration = Duration::from_secs(20);
/// Its program comes from the manager first.
const LONGEST_START: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Life {
    /// Has no cell yet.
    Waiting,
    /// Its cell began at this time and has not said anything yet.
    Starting(Duration),
    /// The next question is at this time.
    Working(Duration),
    /// This question has no answer since this time.
    Asked(u32, Duration),
    Over,
}

pub(crate) struct Hosted {
    pub kind: ViewKind,
    /// Tells its cells apart. None is 0.
    pub serial: u32,
    life: Life,
    now: Duration,
    /// What draws it.
    pub engine: String,
    pub title: String,
    pub icon: String,
    pub problem: String,
    pub(crate) area: Rect,
    is_visible: Option<bool>,
    memory: Option<&'static [AtomicU32]>,
    picture: Option<Pixels>,
    /// The part of it that came last.
    news: Rect,
    changes: u32,
    /// The cell waits until its picture is on the screen.
    is_new: bool,
    pointer: Option<(i32, i32)>,
    /// The button went down in it, so it hears of it until it is up again.
    is_held: bool,
    /// The time on the wall when the steady clock started, as the view knows it.
    started: u64,
    /// How often it may still ask for its description.
    openings: u32,
    /// Its description with the values that it told last.
    description: String,
    arriving: String,
    words: Words,
    elements: Elements,
    outbox: Vec<ToView>,
}

impl Hosted {
    pub fn new(kind: ViewKind, address: &str, scripts: bool) -> Hosted {
        let mut hosted = Hosted {
            kind,
            serial: 0,
            life: Life::Waiting,
            now: Duration::ZERO,
            engine: String::new(),
            title: String::new(),
            icon: String::new(),
            problem: String::new(),
            area: Rect::default(),
            is_visible: None,
            memory: None,
            picture: None,
            news: Rect::default(),
            changes: 0,
            is_new: false,
            pointer: None,
            is_held: false,
            started: 0,
            openings: 0,
            description: String::new(),
            arriving: String::new(),
            words: Words::default(),
            elements: Elements::default(),
            outbox: Vec::new(),
        };
        hosted.open(address, scripts);
        hosted
    }

    /// A view that EvolOS made. Its description comes later.
    pub fn made((title, icon): (String, String)) -> Hosted {
        let mut hosted = Hosted::new(ViewKind::Made, "", false);
        hosted.name(&title, &icon);
        hosted
    }

    pub fn camera(name: &str) -> Hosted {
        let mut hosted = Hosted::new(ViewKind::Camera, "", false);
        hosted.name(name, "");
        hosted
    }

    /// The screen of the computer with this name.
    pub fn remote(name: &str) -> Hosted {
        let mut hosted = Hosted::new(ViewKind::Remote, "", false);
        hosted.name(name, "");
        hosted
    }

    fn name(&mut self, title: &str, icon: &str) {
        (self.title, self.icon) = (short(title), short(icon));
    }

    /// The next version of a made view goes on where the last one was.
    pub fn change(&mut self, (title, icon): (String, String)) {
        if self.is_over() {
            self.restart("", false);
        } else {
            self.open("", false);
        }
        self.name(&title, &icon);
    }

    /// Shows this instead. The last picture stays until there is a new one.
    pub fn open(&mut self, address: &str, scripts: bool) {
        if self.kind == ViewKind::Page {
            self.title.clear();
        }
        self.problem.clear();
        self.words = Words::default();
        self.openings += 1;
        self.outbox.push(ToView::Open {
            address: address.into(),
            scripts,
        });
    }

    /// In a new cell.
    pub fn restart(&mut self, address: &str, scripts: bool) {
        let last = core::mem::replace(self, Hosted::new(self.kind, address, scripts));
        if self.kind == ViewKind::Made {
            self.name(&last.title, &last.icon);
        }
    }

    /// Whether it still waits for its description, which it gets once.
    pub fn takes_description(&mut self) -> bool {
        let is_waiting = self.openings > 0;
        self.openings = self.openings.saturating_sub(1);
        is_waiting
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn is_over(&self) -> bool {
        self.life == Life::Over
    }

    pub fn end(&mut self) {
        self.life = Life::Over;
        self.outbox.clear();
    }

    fn start(&mut self, serial: u32, now: Duration) {
        self.serial = serial;
        self.life = Life::Starting(now);
    }

    pub fn tell(&mut self, message: ToView) {
        if !self.is_over() {
            self.outbox.push(message);
        }
    }

    /// What only the view knows. The rest is for whoever opened it.
    pub fn event(&mut self, event: FromView) -> Option<FromView> {
        // Another computer decides what is in this one. It must not press keys here,
        // name anything or tell a model something.
        let is_fine = matches!(
            event,
            FromView::Engine(_)
                | FromView::Alive(_)
                | FromView::Drawn { .. }
                | FromView::RealSize(_)
                | FromView::Hands(_)
        );
        if self.kind == ViewKind::Remote && !is_fine {
            return None;
        }
        match event {
            FromView::Engine(engine) => {
                self.engine = short(&engine);
                if matches!(self.life, Life::Starting(_)) {
                    self.life = Life::Working(self.now);
                }
            }
            FromView::Alive(number) => {
                if matches!(self.life, Life::Asked(asked, _) if asked == number) {
                    let pause = if self.is_visible == Some(true) {
                        SEEN
                    } else {
                        HIDDEN
                    };
                    self.life = Life::Working(self.now + pause);
                }
            }
            FromView::Title(title) if self.kind == ViewKind::Page => self.title = short(&title),
            FromView::Icon(icon) if self.kind == ViewKind::Page => self.icon = short(&icon),
            FromView::Problem(problem) => self.problem = short(&problem),
            FromView::Drawn {
                width,
                height,
                area,
            } => return self.drawn(width, height, area),
            FromView::Text(text) => self.words.add(&text),
            FromView::Link { text, address } => self.words.add_link(&text, &address),
            FromView::WasRead => self.words.end(),
            FromView::Part { name, y, height } => self.elements.place(name, y, height),
            FromView::Values { text, is_last } => self.keep_values(&text, is_last),
            other => return Some(other),
        }
        None
    }

    fn keep_values(&mut self, text: &str, is_last: bool) {
        if self.arriving.len() + text.len() <= LONGEST_DESCRIPTION {
            self.arriving.push_str(text);
        }
        if is_last {
            self.description = core::mem::take(&mut self.arriving);
            self.words.changed();
        }
    }

    fn drawn(&mut self, width: u32, height: u32, area: Area) -> Option<FromView> {
        let (wide, high) = (width as i32, height as i32);
        let news = whole(area);
        let is_asked = (wide, high) == (self.area.width, self.area.height);
        // An older size has no answer, because the newer one is one.
        let pixels = self.memory.filter(|_| is_asked);
        let picture = pixels.and_then(|points| Pixels::new(points, wide, high))?;
        self.changes = self.changes.wrapping_add(1).max(1);
        let is_same = self
            .picture
            .is_some_and(|last| last.size() == picture.size());
        self.news = if is_same && !self.is_new {
            news
        } else {
            Rect::new(0, 0, wide, high)
        };
        self.picture = Some(picture);
        self.words.changed();
        if self.is_visible == Some(true) {
            self.is_new = true;
        } else {
            self.tell(ToView::Shown);
        }
        Some(FromView::Drawn {
            width,
            height,
            area,
        })
    }

    fn give_memory(&mut self, points: &'static [AtomicU32]) {
        self.memory = Some(points);
    }

    pub fn has_picture(&self) -> bool {
        self.picture.is_some()
    }

    /// The last picture in this area, which decides how large the next one is.
    pub fn view(&mut self, area: Rect) -> Vec<Item> {
        if self.elements.are_shown() {
            return Vec::new();
        }
        if (area.width, area.height) != (self.area.width, self.area.height) && !area.is_empty() {
            let most = MAX_VIEW as i32;
            self.tell(ToView::Size {
                width: area.width.min(most) as u32,
                height: area.height.min(most) as u32,
            });
        }
        self.area = area;
        if core::mem::take(&mut self.is_new) {
            self.tell(ToView::Shown);
        }
        let Some(pixels) = self.picture else {
            return Vec::new();
        };
        let place = (area.x, area.y);
        let news = Rect {
            x: area.x + self.news.x,
            y: area.y + self.news.y,
            ..self.news
        };
        // Only the second one differs after a small change.
        [(0, area), (self.changes, news.intersection(area))]
            .into_iter()
            .map(|(change, visible)| {
                let mut pixels = pixels;
                pixels.change = change;
                let shape = Shape::Picture { place, pixels };
                Item { shape, visible }
            })
            .collect()
    }

    fn set_visible(&mut self, is_visible: bool) {
        if self.is_visible == Some(is_visible) {
            return;
        }
        self.is_visible = Some(is_visible);
        self.tell(ToView::Visible(is_visible));
        if !is_visible && core::mem::take(&mut self.is_new) {
            self.tell(ToView::Shown);
        }
        if is_visible && matches!(self.life, Life::Working(_)) {
            self.life = Life::Working(self.now);
        }
    }

    fn set_started(&mut self, started: u64) {
        if self.started != started {
            self.started = started;
            self.tell(ToView::Started(started));
        }
    }

    /// Whether it does not answer at the moment.
    fn is_silent(&self) -> bool {
        matches!(self.life, Life::Asked(_, since) if self.now.saturating_sub(since) > SILENT)
    }

    pub fn tick(&mut self, now: Duration) {
        self.now = now;
        match self.life {
            Life::Starting(since) if now.saturating_sub(since) > LONGEST_START => self.end(),
            Life::Asked(_, since) if now.saturating_sub(since) > HUNG => self.end(),
            Life::Working(next) if now >= next => {
                let number = now.as_millis() as u32;
                self.life = Life::Asked(number, now);
                self.tell(ToView::Check(number));
            }
            _ => {}
        }
    }

    pub fn rest(&self) -> Option<Duration> {
        let end = match self.life {
            Life::Starting(since) => since + LONGEST_START,
            Life::Asked(_, since) => since + HUNG,
            Life::Working(next) => {
                let next = next.saturating_sub(self.now);
                return Some(
                    self.words
                        .rest(self.now)
                        .map_or(next, |rest| rest.min(next)),
                );
            }
            Life::Waiting | Life::Over => return None,
        };
        Some(end.saturating_sub(self.now) + Duration::from_millis(1))
    }

    /// Whether the view gets this key. It says so if it has no use for it.
    pub fn key(&mut self, key: Key, letter: Option<char>) -> bool {
        if key.usage == keys::ESCAPE && self.is_silent() || self.kind == ViewKind::Remote {
            // See [`Hosted::key_there`].
            return false;
        }
        self.tell(ToView::Key { key, letter });
        true
    }

    /// For the computer whose screen it shows. That one knows the letters by itself.
    pub fn key_there(&mut self, key: Key) {
        self.tell(ToView::Key { key, letter: None });
    }

    pub fn step(&mut self, forward: bool) -> bool {
        let key = Key {
            usage: keys::TAB,
            shift: !forward,
            ..Key::default()
        };
        !self.is_silent() && self.key(key, None)
    }

    /// Returns whether the button is down in it.
    pub fn point(&mut self, (x, y): (i32, i32), pressed: bool) -> bool {
        let is_inside = self.area.contains((x, y));
        let was_held = self.is_held;
        if self.kind == ViewKind::Remote && was_held && !pressed && (x, y) == NOWHERE {
            // A place outside of it would be the end of a movement there.
            self.leave();
        }
        self.is_held = pressed && (is_inside || was_held);
        let place = (is_inside || was_held).then_some((x - self.area.x, y - self.area.y));
        if place.is_some() || self.pointer.is_some() {
            let (x, y) = place.unwrap_or((-1, -1));
            self.tell(ToView::Pointer { x, y, pressed });
        }
        self.pointer = place.filter(|_| is_inside || self.is_held);
        self.is_held
    }

    pub fn wheel(&mut self, steps: i32) {
        self.tell(ToView::Wheel(steps));
    }

    pub fn leave(&mut self) {
        self.tell(ToView::Leave);
    }

    /// The person comes to the view.
    pub fn begin(&mut self) {
        if self.kind == ViewKind::Made {
            self.tell(ToView::Begin);
        }
    }

    /// What it shows, as far as it was read.
    pub fn in_words(&self) -> Option<&str> {
        self.words.text()
    }

    pub fn use_element(&mut self, name: &str, value: Option<&str>) {
        for piece in value.into_iter().flat_map(parts) {
            self.tell(ToView::Value(piece.into()));
        }
        self.tell(ToView::Use {
            name: name[..name.floor_char_boundary(MAX_TEXT)].into(),
            has_value: value.is_some(),
        });
        self.words.hurry();
    }

    fn take_messages(&mut self) -> Vec<ToView> {
        core::mem::take(&mut self.outbox)
    }
}

fn whole(area: Area) -> Rect {
    let number = |value: u32| value.min(MAX_VIEW) as i32;
    Rect::new(
        number(area.x),
        number(area.y),
        number(area.width),
        number(area.height),
    )
}

fn short(text: &str) -> String {
    one_line(text).chars().take(MAX_TITLE).collect()
}

#[cfg(test)]
pub(crate) mod tests;
