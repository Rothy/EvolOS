//! Answers the program with the window and keeps the picture up to date.

use std::{collections::VecDeque, iter, mem, sync::Arc, time::Duration};

use blitz_traits::net::Url;
use evolos_protocol::{
    Area, FromView, Key, MAX_CONTENT, MAX_LINK_TEXT, MAX_TEXT, MAX_VIEW, ToView, keys,
};
use keyboard_types::{Key as Meaning, NamedKey};

use crate::{
    ENGINE,
    forms::Content,
    page::{Page, Writing},
    wishes::{Chosen, Wishes, letters},
};

/// How often a page that moves is drawn.
const MOVING: Duration = Duration::from_millis(33);
/// For one turn of the wheel and for an arrow key.
const TURN: f64 = 110.0;
const LINE: f64 = 48.0;
/// What stays in the window when a key moves the page by a whole one.
const KEPT: u32 = 64;
/// Longer than any page.
const FAR: f64 = 1e9;

const AT_LIMIT: &str = "The scripts have reached a limit.";

/// The page itself on its way.
struct Opening {
    id: u32,
    address: String,
    data: Vec<u8>,
    is_whole: bool,
    has_scripts: bool,
}

pub struct View {
    page: Option<Page>,
    opening: Option<Opening>,
    wishes: Arc<Wishes>,
    size: (u32, u32),
    /// Has the colors in the order in which the page is drawn.
    picture: Vec<u8>,
    is_visible: bool,
    /// The program still looks at the last picture.
    is_busy: bool,
    is_changed: bool,
    /// Nothing in the shared memory belongs to this page and size.
    is_whole: bool,
    pointer: Option<(f32, f32)>,
    is_pressed: bool,
    title: String,
    /// When the time was 0, since 1970.
    started: Duration,
    /// Scripts ran the last time. They get a pause as long as between two pictures.
    ran: Duration,
    are_scripts_over: bool,
    says: VecDeque<FromView>,
}

impl Default for View {
    fn default() -> View {
        View {
            page: None,
            opening: None,
            wishes: Arc::default(),
            size: (0, 0),
            picture: Vec::new(),
            is_visible: true,
            is_busy: false,
            is_changed: false,
            is_whole: true,
            pointer: None,
            is_pressed: false,
            title: String::new(),
            started: Duration::ZERO,
            ran: Duration::ZERO,
            are_scripts_over: false,
            says: VecDeque::from([FromView::Engine(ENGINE.into())]),
        }
    }
}

/// Cuts a text at the borders of its letters.
fn pieces(text: &str, most: usize) -> impl Iterator<Item = &str> {
    let mut rest = text;
    iter::from_fn(move || {
        let (piece, others) = rest.split_at(rest.floor_char_boundary(most));
        rest = others;
        (!piece.is_empty()).then_some(piece)
    })
}

/// What a key does in a field. The others keep their meaning for the page.
fn writing(key: Key, letter: Option<char>) -> Option<Writing> {
    let named = match key.usage {
        keys::ENTER | keys::KEYPAD_ENTER => Some(NamedKey::Enter),
        keys::BACKSPACE => Some(NamedKey::Backspace),
        keys::DELETE => Some(NamedKey::Delete),
        keys::LEFT => Some(NamedKey::ArrowLeft),
        keys::RIGHT => Some(NamedKey::ArrowRight),
        keys::UP => Some(NamedKey::ArrowUp),
        keys::DOWN => Some(NamedKey::ArrowDown),
        keys::HOME => Some(NamedKey::Home),
        keys::END => Some(NamedKey::End),
        _ => None,
    };
    // With the right Alt key, some keyboards also hold Control.
    let is_order = (key.control || key.alt) && !key.alt_graph;
    let meaning = match (named, letter) {
        (Some(_), _) if key.alt || key.alt_graph => return None,
        (Some(named), _) => Meaning::Named(named),
        (None, _) if is_order => {
            // Everything. There is no clipboard here for the other orders.
            let is_all = key.control && !key.alt && letter.is_some_and(|it| "aA".contains(it));
            return is_all.then(|| Writing::new(Meaning::Character("a".into()), false, true));
        }
        (None, Some(letter)) if !letter.is_control() => {
            return Some(Writing::new(
                Meaning::Character(letter.into()),
                key.shift,
                false,
            ));
        }
        _ => return None,
    };
    Some(Writing::new(meaning, key.shift, key.control))
}

impl View {
    /// What to tell the program, in order.
    pub fn next_message(&mut self) -> Option<FromView> {
        self.says.pop_front()
    }

    pub fn has_messages(&self) -> bool {
        !self.says.is_empty()
    }

    pub fn take(&mut self, event: ToView, now: Duration) {
        // A script alone must not lead a person to another page.
        self.wishes.take_chosen();
        let is_from_person = match event {
            ToView::Key { .. } => true,
            ToView::Pointer { pressed, .. } => pressed != self.is_pressed,
            _ => false,
        };
        match event {
            ToView::Open { address, scripts } => self.open(address, scripts),
            ToView::Size { width, height } => self.resize(width, height, now),
            ToView::Shown => self.is_busy = false,
            ToView::Visible(is_visible) => self.is_visible = is_visible,
            ToView::Key { key, letter } => {
                if !self.key(key, letter, now) {
                    self.says.push_back(FromView::Unused(key));
                }
            }
            ToView::Pointer { x, y, pressed } => self.point(x, y, pressed, now),
            ToView::Wheel(turns) => {
                let (x, y) = self.pointer.unwrap_or_default();
                if let Some(page) = &mut self.page {
                    page.wheel(x, y, f64::from(turns) * TURN, now);
                }
            }
            ToView::Leave => {
                if let Some(page) = &mut self.page {
                    page.leave_focus();
                }
            }
            ToView::Check(number) => self.says.push_front(FromView::Alive(number)),
            ToView::Found { id, address } => match self.opening_of(id) {
                Some(opening) => opening.address = address,
                None => self.wishes.found(id, address),
            },
            ToView::Data { id, data } => match self.opening_of(id) {
                Some(opening) => opening.data.extend(data),
                None => self.wishes.data(id, &data),
            },
            ToView::Done { id } => match self.opening_of(id) {
                Some(opening) => {
                    opening.is_whole = true;
                    self.read(now);
                }
                None => self.wishes.done(id),
            },
            ToView::Failed { id } => {
                if self.opening.take_if(|opening| opening.id == id).is_none() {
                    self.wishes.failed(id);
                }
            }
            ToView::Read => self.tell_content(now),
            ToView::Use { .. } => self.says.push_back(FromView::Used {
                is_done: false,
                text: "The AI can only read web pages.".into(),
            }),
            ToView::Cookies { text, is_last } => self.wishes.add_cookies(&text, is_last),
            ToView::Started(started) => self.started = Duration::from_millis(started),
            ToView::Begin | ToView::Parts { .. } | ToView::Value(_) | ToView::RealSize(_) => {}
        }
        self.tell_cookies();
        if let Some(chosen) = self.wishes.take_chosen().filter(|_| is_from_person) {
            self.tell_chosen(chosen);
        }
    }

    fn tell_chosen(&mut self, Chosen { address, content }: Chosen) {
        let Some(Content { kind, data }) = content else {
            return self.says.push_back(FromView::Open { address });
        };
        // One byte too many says that it was too much.
        let data = &data[..data.len().min(MAX_CONTENT + 1)];
        let parts = data.chunks(MAX_TEXT);
        self.says
            .extend(parts.map(|part| FromView::Content(part.to_vec())));
        self.says.push_back(FromView::Send { address, kind });
    }

    fn tell_cookies(&mut self) {
        let cookies = self.wishes.take_set_cookies();
        self.says.extend(cookies.into_iter().map(FromView::Cookie));
    }

    fn opening_of(&mut self, id: u32) -> Option<&mut Opening> {
        self.opening.as_mut().filter(|opening| opening.id == id)
    }

    fn open(&mut self, address: String, has_scripts: bool) {
        self.page = None;
        self.wishes.forget();
        self.title.clear();
        self.is_pressed = false;
        let id = self.wishes.next_id();
        self.says.push_back(FromView::Load {
            id,
            address: address.clone(),
        });
        self.opening = Some(Opening {
            id,
            address,
            data: Vec::new(),
            is_whole: false,
            has_scripts,
        });
        self.are_scripts_over = false;
    }

    /// A page chooses its pictures by the size of the window, so it waits for it.
    fn read(&mut self, now: Duration) {
        if self.points() == 0 {
            return;
        }
        let Some(opening) = self.opening.take_if(|opening| opening.is_whole) else {
            return;
        };
        let Ok(address) = Url::parse(&opening.address) else {
            return;
        };
        self.wishes
            .set_old_letters(str::from_utf8(&opening.data).is_err());
        let text = letters(opening.data);
        let since = opening.has_scripts.then_some(self.started);
        let page = Page::new(&text, address, self.wishes.clone(), self.size, now, since);
        self.page = Some(page);
        self.is_changed = true;
        self.is_whole = true;
    }

    fn resize(&mut self, width: u32, height: u32, now: Duration) {
        self.size = (width.min(MAX_VIEW), height.min(MAX_VIEW));
        self.picture = vec![0; self.points() * 4];
        self.is_busy = false;
        self.is_changed = true;
        self.is_whole = true;
        if let Some(page) = &mut self.page {
            page.resize(self.size);
        }
        self.read(now);
    }

    /// How many points the shared memory needs.
    fn points(&self) -> usize {
        self.size.0 as usize * self.size.1 as usize
    }

    fn point(&mut self, x: i32, y: i32, is_pressed: bool, now: Duration) {
        let Some(page) = &mut self.page else {
            return;
        };
        let (width, height) = (self.size.0 as i32, self.size.1 as i32);
        let is_inside = (0..width).contains(&x) && (0..height).contains(&y);
        if is_inside {
            page.point(x as f32, y as f32, is_pressed, self.is_pressed, now);
            self.pointer = Some((x as f32, y as f32));
        } else if self.pointer.take().is_some() {
            page.leave(now);
        }
        self.is_pressed = is_pressed && is_inside;
    }

    /// False if the page has no use for it.
    fn key(&mut self, key: Key, letter: Option<char>, now: Duration) -> bool {
        let Some(page) = &mut self.page else {
            return false;
        };
        if page.is_writing()
            && let Some(writing) = writing(key, letter)
        {
            page.write(writing, now);
            return true;
        }
        if key.control || key.alt || key.alt_graph {
            return false;
        }
        let window = f64::from(self.size.1.saturating_sub(KEPT).max(KEPT));
        match key.usage {
            keys::TAB => return page.move_focus(key.shift),
            keys::ESCAPE => return page.leave_focus(),
            keys::ENTER | keys::KEYPAD_ENTER => return page.press(now),
            keys::SPACE if page.press(now) => {}
            keys::SPACE if key.shift => page.scroll(-window),
            keys::SPACE | keys::PAGE_DOWN => page.scroll(window),
            keys::PAGE_UP => page.scroll(-window),
            keys::DOWN => page.scroll(LINE),
            keys::UP => page.scroll(-LINE),
            keys::HOME => page.scroll(-FAR),
            keys::END => page.scroll(FAR),
            _ => return false,
        }
        true
    }

    /// When the page wants to be drawn again without a new message.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        let page = self.page.as_ref().filter(|_| self.can_draw())?;
        let next = page.next_script();
        let wait = next.map(|next| next.max(self.ran + MOVING).saturating_sub(now));
        match page.is_moving() {
            true => Some(wait.map_or(MOVING, |wait| wait.min(MOVING))),
            false => wait,
        }
    }

    fn is_script_due(&self, now: Duration) -> bool {
        let next = self.page.as_ref().and_then(Page::next_script);
        next.is_some_and(|next| next.max(self.ran + MOVING) <= now)
    }

    fn can_draw(&self) -> bool {
        self.is_visible && !self.is_busy && self.points() > 0
    }

    /// Draws into the memory that the program shows, if something is new.
    pub fn draw(&mut self, memory: &mut [u32], now: Duration) {
        if !self.can_draw() || memory.len() < self.points() {
            return;
        }
        let is_due = self.is_script_due(now);
        let Some(page) = &mut self.page else {
            return;
        };
        self.is_changed |= is_due || self.wishes.take_changed() || page.is_moving();
        if !self.is_changed {
            return;
        }
        // The answer with missing styles is the next change.
        self.is_changed = false;
        self.ran = now;
        page.arrange(now);
        let cookies = self.wishes.take_set_cookies();
        self.says.extend(cookies.into_iter().map(FromView::Cookie));
        if page.has_stopped_scripts() && !mem::replace(&mut self.are_scripts_over, true) {
            self.says.push_back(FromView::Problem(AT_LIMIT.into()));
        }
        for (id, address) in self.wishes.take_wanted() {
            self.says.push_back(FromView::Load { id, address });
        }
        if page.is_waiting() {
            return;
        }
        let title = page.title();
        if title != self.title {
            self.says.push_back(FromView::Title(title.clone()));
            self.title = title;
        }
        page.draw(&mut self.picture);
        self.show(memory);
    }

    /// Copies the lines that differ and names them.
    fn show(&mut self, memory: &mut [u32]) {
        let (width, height) = self.size;
        let lines = memory.chunks_exact_mut(width as usize);
        let drawn = self.picture.chunks_exact(width as usize * 4);
        let mut changed: Option<(u32, u32)> = None;
        for (y, (line, drawn)) in (0..height).zip(lines.zip(drawn)) {
            let mut is_new = self.is_whole;
            for (point, color) in line.iter_mut().zip(drawn.as_chunks::<4>().0) {
                let color = u32::from_be_bytes([0, color[0], color[1], color[2]]);
                is_new |= *point != color;
                *point = color;
            }
            if is_new {
                changed = Some((changed.map_or(y, |(first, _)| first), y));
            }
        }
        self.is_whole = false;
        if let Some((first, last)) = changed {
            self.is_busy = true;
            self.says.push_back(FromView::Drawn {
                width,
                height,
                area: Area {
                    x: 0,
                    y: first,
                    width,
                    height: last - first + 1,
                },
            });
        }
    }

    fn tell_content(&mut self, now: Duration) {
        if let Some(page) = &mut self.page {
            page.arrange(now);
            self.is_changed = true;
            let (text, links) = page.content();
            for piece in pieces(&text, MAX_TEXT) {
                self.says.push_back(FromView::Text(piece.into()));
            }
            for (text, address) in links {
                let text = text[..text.floor_char_boundary(MAX_LINK_TEXT)].into();
                if address.len() <= MAX_TEXT {
                    self.says.push_back(FromView::Link { text, address });
                }
            }
        }
        self.says.push_back(FromView::WasRead);
    }
}

#[cfg(test)]
mod tests;
