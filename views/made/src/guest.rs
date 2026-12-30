//! A view in a cell of its own: takes messages, draws into shared memory.

use alloc::{
    collections::VecDeque,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use core::{
    mem::{replace, take},
    time::Duration,
};
use evolos_elements::{
    editor::Edit,
    flow::At,
    font::Fonts,
    paint::{Item, Picture, Rect, Shape, damage},
    scene::Scene,
    style::GROUND,
};
use evolos_protocol::{Area, FromView, MAX_TEXT, MAX_VIEW, ToView, parts};
use evolos_view_parts::{Checked, Parts};
use evolos_views::{Description, begin_with, check, description::Value};

use crate::{Live, Made, Screen};

pub const ENGINE: &str = concat!("EvolOS views ", env!("CARGO_PKG_VERSION"));
/// Between two pictures of something that moves.
const PICTURE: Duration = Duration::from_millis(16);
/// Between two looks at the time while nobody sees it, and between two lists of
/// values.
const SECOND: Duration = Duration::from_secs(1);
const LONGEST_REST: Duration = Duration::from_secs(60);
/// The checker allows less.
const LONGEST_DESCRIPTION: usize = 1 << 20;
const LONGEST_VALUE: usize = 1 << 20;
/// Between two parts.
const GAP: i32 = 8;

/// What a description becomes if nothing is wrong with it.
pub enum Ready {
    Json(Description),
    Parts(Checked),
}

impl Ready {
    pub fn read(text: &str) -> Option<Ready> {
        if is_in_parts(text) {
            let view = evolos_view_parts::check(&Parts::read(text).ok()?).ok()?;
            Some(Ready::Parts(view))
        } else {
            check(text).ok().map(Ready::Json)
        }
    }
}

/// Otherwise the description of a view is one JSON object.
pub fn is_in_parts(description: &str) -> bool {
    description.starts_with("=== ")
}

/// The own elements that are shown instead of the view.
struct Only {
    names: Vec<String>,
    height: i32,
    ground: u32,
    /// Where they were last, as it was told.
    told: Vec<(i32, i32)>,
}

/// The values of a view that is no view in parts, for the program that keeps it.
struct Kept {
    description: String,
    values: Vec<Value>,
    /// When the last ones went out.
    told: Option<Duration>,
    /// Something happened since the last look.
    may_differ: bool,
}

pub struct Guest {
    screen: Option<Screen>,
    is_in_parts: bool,
    kept: Option<Kept>,
    /// What still arrives, with its number.
    opening: Option<(u32, Vec<u8>)>,
    last: u32,
    fonts: Fonts,
    items: Vec<Item>,
    size: (i32, i32),
    is_visible: bool,
    /// The program looks at the picture.
    is_busy: bool,
    is_changed: bool,
    /// The memory does not hold the last picture.
    is_whole: bool,
    only: Option<Only>,
    /// On the clock on the wall, in milliseconds.
    started: u64,
    ticked: Duration,
    has_keys: bool,
    problem: String,
    /// For the next element that is used.
    value: String,
    says: VecDeque<FromView>,
}

impl Default for Guest {
    fn default() -> Guest {
        Guest {
            screen: None,
            is_in_parts: false,
            kept: None,
            opening: None,
            last: 0,
            fonts: Fonts::new(),
            items: Vec::new(),
            size: (0, 0),
            is_visible: true,
            is_busy: false,
            is_changed: false,
            is_whole: true,
            only: None,
            started: 0,
            ticked: Duration::ZERO,
            has_keys: true,
            problem: String::new(),
            value: String::new(),
            says: VecDeque::from([FromView::Engine(ENGINE.into())]),
        }
    }
}

impl Guest {
    pub fn take(&mut self, event: ToView, now: Duration) {
        match event {
            ToView::Open { .. } => {
                self.last = self.last.wrapping_add(1);
                self.opening = Some((self.last, Vec::new()));
                self.says.push_back(FromView::Load {
                    id: self.last,
                    address: String::new(),
                });
            }
            ToView::Data { id, data } => {
                let data = data.get(..MAX_TEXT).unwrap_or(&data);
                if let Some((of, all)) = &mut self.opening
                    && *of == id
                    && all.len() < LONGEST_DESCRIPTION
                {
                    all.extend(data);
                }
            }
            ToView::Done { id } => {
                if let Some((_, data)) = self.opening.take_if(|(of, _)| *of == id) {
                    self.begin(&String::from_utf8(data).unwrap_or_default(), now);
                }
            }
            ToView::Failed { id } => {
                if self.opening.take_if(|(of, _)| *of == id).is_some() {
                    self.tell_problem("The description of this view is gone.".into());
                }
            }
            ToView::Size { width, height } => {
                self.size = (width.min(MAX_VIEW) as i32, height.min(MAX_VIEW) as i32);
                self.is_busy = false;
                (self.is_changed, self.is_whole) = (true, true);
            }
            ToView::Shown => self.is_busy = false,
            ToView::Visible(is_visible) => self.is_visible = is_visible,
            ToView::Started(started) => {
                self.started = started;
                self.pass_time(now);
            }
            ToView::Check(number) => self.says.push_front(FromView::Alive(number)),
            ToView::Read => self.tell_content(),
            ToView::Parts {
                names,
                height,
                ground,
            } => {
                self.only = (!names.is_empty()).then_some(Only {
                    names,
                    height: height.min(MAX_VIEW) as i32,
                    ground,
                    told: Vec::new(),
                });
                (self.is_changed, self.is_whole) = (true, true);
            }
            ToView::Begin => {
                self.has_keys = true;
                self.act(now, |screen, _| screen.open());
            }
            ToView::Leave => {
                self.has_keys = false;
                self.act(now, |screen, _| screen.leave());
                if let Some(kept) = &mut self.kept {
                    kept.told = None;
                }
            }
            ToView::Key { key, letter } => {
                self.has_keys = true;
                let edit = Edit::of(key, letter);
                if self.act(now, |screen, fonts| screen.key(fonts, key, edit)) != Some(true) {
                    self.says.push_back(FromView::Unused(key));
                }
            }
            ToView::Pointer { x, y, pressed } => {
                self.has_keys |= pressed;
                self.act(now, |screen, fonts| screen.point(fonts, (x, y), pressed));
            }
            ToView::Wheel(steps) => {
                self.act(now, |screen, _| screen.wheel(steps));
            }
            ToView::Value(piece) => {
                if self.value.len() < LONGEST_VALUE {
                    self.value.push_str(&piece);
                }
            }
            ToView::Use { name, has_value } => {
                let value = take(&mut self.value);
                let value = has_value.then_some(&*value);
                let used = self.act(now, |screen, _| screen.use_element(&name, value));
                let used = used.unwrap_or_else(|| Err("This view is not open yet.".into()));
                let is_done = used.is_ok();
                let text = used.unwrap_or_else(|problem| problem);
                let text = text[..text.floor_char_boundary(MAX_TEXT)].into();
                self.says.push_back(FromView::Used { is_done, text });
            }
            // It has only one file and no cookies.
            ToView::Cookies { .. } | ToView::Found { .. } | ToView::RealSize(_) => {}
        }
    }

    fn act<R>(
        &mut self,
        now: Duration,
        act: impl FnOnce(&mut Screen, &mut Fonts) -> R,
    ) -> Option<R> {
        self.pass_time(now);
        self.look_again();
        Some(act(self.screen.as_mut()?, &mut self.fonts))
    }

    fn look_again(&mut self) {
        self.is_changed = true;
        if let Some(kept) = &mut self.kept {
            kept.may_differ = true;
        }
    }

    /// Shows this. The next version of a view in parts goes on where the one
    /// before was.
    fn begin(&mut self, description: &str, now: Duration) {
        let Some(ready) = Ready::read(description) else {
            return self.tell_problem("This view cannot be shown.".into());
        };
        let seconds = self.seconds(now);
        let seed = self.wall(now) ^ (now.as_nanos() as u64).rotate_left(32);
        let was_in_parts = replace(&mut self.is_in_parts, matches!(ready, Ready::Parts(_)));
        self.kept = None;
        self.screen = Some(match (ready, self.screen.take()) {
            (Ready::Parts(ready), Some(mut screen)) if was_in_parts => {
                screen.change(ready);
                screen
            }
            (Ready::Parts(view), _) => Screen::parts(Live::new(view, seconds, seed)),
            (Ready::Json(view), _) => {
                self.kept = Some(Kept {
                    description: description.into(),
                    values: view.values.clone(),
                    told: None,
                    may_differ: true,
                });
                Screen::new(Made::new(view, seconds, seed))
            }
        });
        self.ticked = now;
        self.is_changed = true;
        self.problem.clear();
        if !self.has_keys
            && let Some(screen) = &mut self.screen
        {
            screen.leave();
        }
    }

    /// In milliseconds. Without a known time, the steady clock has to do.
    fn wall(&self, now: Duration) -> u64 {
        self.started.saturating_add(now.as_millis() as u64)
    }

    fn seconds(&self, now: Duration) -> f64 {
        self.wall(now) as f64 / 1000.0
    }

    fn pass_time(&mut self, now: Duration) {
        let seconds = self.seconds(now);
        if let Some(screen) = &mut self.screen
            && screen.needs_time()
        {
            screen.tick(seconds);
            self.ticked = now;
            self.look_again();
        }
    }

    /// When the view wants to hear of the time. Only what is seen moves.
    fn due(&self) -> Option<Duration> {
        let rest = self.screen.as_ref()?.rest()?;
        let rest = Duration::try_from_secs_f64(rest).unwrap_or(LONGEST_REST);
        let least = if self.is_visible { PICTURE } else { SECOND };
        Some(self.ticked + rest.max(least))
    }

    /// Until it has something to do without a new message.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        let kept = self.kept.as_ref().filter(|kept| kept.may_differ);
        let values = kept.map(|kept| kept.told.map_or(now, |told| told + SECOND));
        let next = self.due().into_iter().chain(values).min()?;
        Some(next.saturating_sub(now))
    }

    pub fn next_message(&mut self) -> Option<FromView> {
        self.says.pop_front()
    }

    /// Draws into the memory that the program shows, if something is new.
    pub fn draw(&mut self, memory: &mut [u32], now: Duration) {
        if let Some(area) = self.look(memory.len(), now) {
            let (width, height) = self.size;
            let mut picture = Picture {
                width,
                height,
                pixels: &mut memory[..(width * height) as usize],
            };
            picture.paint(&self.items, area, &mut self.fonts);
        }
    }

    /// What the last picture consists of.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn screen(&self) -> Option<&Screen> {
        self.screen.as_ref()
    }

    /// Decides what comes into memory with room for so many points, and which
    /// part of it is new.
    pub fn look(&mut self, room: usize, now: Duration) -> Option<Rect> {
        if self.due().is_some_and(|due| due <= now) {
            self.pass_time(now);
        }
        self.tell_values(now);
        if let Some(screen) = &self.screen {
            let problem = screen.problem().map(ToString::to_string);
            self.tell_problem(problem.unwrap_or_default());
        }
        let (width, height) = self.size;
        let points = (width * height) as usize;
        let can_draw = self.is_visible && !self.is_busy && points > 0;
        if !can_draw || !self.is_changed || room < points {
            return None;
        }
        let whole = Rect::new(0, 0, width, height);
        let items = self.shown(whole)?;
        self.is_changed = false;
        let area = if replace(&mut self.is_whole, false) {
            whole
        } else {
            damage(&self.items, &items).intersection(whole)
        };
        self.items = items;
        if area.is_empty() {
            return None;
        }
        self.is_busy = true;
        self.says.push_back(FromView::Drawn {
            width: width as u32,
            height: height as u32,
            area: Area {
                x: area.x as u32,
                y: area.y as u32,
                width: area.width as u32,
                height: area.height as u32,
            },
        });
        Some(area)
    }

    fn shown(&mut self, whole: Rect) -> Option<Vec<Item>> {
        let screen = self.screen.as_mut()?;
        let ground = |color| Item {
            shape: Shape::Box {
                rect: whole,
                radius: 0,
                color,
                border: None,
            },
            visible: whole,
        };
        let Some(only) = &mut self.only else {
            let mut items = vec![ground(GROUND)];
            items.extend(screen.view(&mut self.fonts, whole));
            return Some(items);
        };
        let mut items = vec![ground(only.ground)];
        let mut scene = Scene::<()>::new(&mut self.fonts, whole);
        let mut places = Vec::new();
        let mut y = 0;
        for name in &only.names {
            let at = At::new(0, y, whole.width);
            let height = screen.draw_element(name, &mut scene, at, only.height);
            let height = height.unwrap_or(0).clamp(0, only.height);
            places.push((y, height));
            y += height + GAP;
        }
        items.extend(scene.finish().items);
        if only.told != places {
            for (name, (y, height)) in only.names.iter().zip(&places) {
                self.says.push_back(FromView::Part {
                    name: name.clone(),
                    y: *y as u32,
                    height: *height as u32,
                });
            }
            only.told = places;
        }
        Some(items)
    }

    fn tell_problem(&mut self, problem: String) {
        if problem != self.problem {
            let text = problem[..problem.floor_char_boundary(MAX_TEXT)].into();
            self.says.push_back(FromView::Problem(text));
            self.problem = problem;
        }
    }

    fn tell_content(&mut self) {
        let words = self.screen.as_mut().map(|screen| screen.in_words());
        for piece in parts(&words.unwrap_or_default()) {
            self.says.push_back(FromView::Text(piece.into()));
        }
        self.says.push_back(FromView::WasRead);
    }

    fn tell_values(&mut self, now: Duration) {
        let (Some(screen), Some(kept)) = (&self.screen, &mut self.kept) else {
            return;
        };
        if !kept.may_differ || kept.told.is_some_and(|told| now < told + SECOND) {
            return;
        }
        kept.may_differ = false;
        let values = screen.values();
        if values == kept.values {
            return;
        }
        let text = begin_with(&kept.description, &values);
        kept.values = values;
        kept.told = Some(now);
        let mut rest = parts(&text).peekable();
        while let Some(text) = rest.next() {
            let is_last = rest.peek().is_none();
            let text = text.into();
            self.says.push_back(FromView::Values { text, is_last });
        }
    }
}

#[cfg(test)]
mod tests;
