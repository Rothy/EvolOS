//! A view in its own cell, as the program with the window sees it. What comes
//! from the cell can be anything.

mod places;

use alloc::{string::String, vec::Vec};
use core::{sync::atomic::AtomicU32, time::Duration};
use evolos_elements::{
    paint::{Item, Rect, Shape},
    pixels::Pixels,
};
use evolos_protocol::{Area, FromView, Key, MAX_VIEW, ToView, ViewKind, keys};

use crate::kept::one_line;
pub use places::Order;
pub(crate) use places::Places;

const MAX_TITLE: usize = 200;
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
    area: Rect,
    is_visible: Option<bool>,
    memory: Option<&'static [AtomicU32]>,
    picture: Option<Pixels>,
    /// The part of it that came last.
    news: Rect,
    changes: u32,
    /// The cell waits until its picture is on the screen.
    is_new: bool,
    pointer: Option<(i32, i32)>,
    outbox: Vec<ToView>,
}

impl Hosted {
    pub fn new(kind: ViewKind, address: &str) -> Hosted {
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
            outbox: Vec::new(),
        };
        hosted.open(address);
        hosted
    }

    /// Shows this instead. The last picture stays until there is a new one.
    pub fn open(&mut self, address: &str) {
        self.title.clear();
        self.problem.clear();
        self.outbox.push(ToView::Open {
            address: address.into(),
            scripts: false,
        });
    }

    /// In a new cell.
    pub fn restart(&mut self, address: &str) {
        *self = Hosted::new(self.kind, address);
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
            FromView::Title(title) => self.title = short(&title),
            FromView::Icon(icon) => self.icon = short(&icon),
            FromView::Problem(problem) => self.problem = short(&problem),
            FromView::Drawn {
                width,
                height,
                area,
            } => return self.drawn(width, height, area),
            other => return Some(other),
        }
        None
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
            Life::Working(next) => return Some(next.saturating_sub(self.now)),
            Life::Waiting | Life::Over => return None,
        };
        Some(end.saturating_sub(self.now) + Duration::from_millis(1))
    }

    /// Whether the view gets this key. It says so if it has no use for it.
    pub fn key(&mut self, key: Key, letter: Option<char>) -> bool {
        if key.usage == keys::ESCAPE && self.is_silent() {
            return false;
        }
        self.tell(ToView::Key { key, letter });
        true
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
        let place = is_inside.then_some((x - self.area.x, y - self.area.y));
        if place.is_some() || self.pointer.is_some() {
            let (x, y) = place.unwrap_or((-1, -1));
            self.tell(ToView::Pointer { x, y, pressed });
        }
        self.pointer = place;
        pressed && is_inside
    }

    pub fn wheel(&mut self, steps: i32) {
        self.tell(ToView::Wheel(steps));
    }

    pub fn leave(&mut self) {
        self.tell(ToView::Leave);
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
