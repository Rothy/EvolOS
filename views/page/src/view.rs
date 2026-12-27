//! Answers the program with the window and keeps the picture up to date.

use std::{collections::VecDeque, iter, sync::Arc, time::Duration};

use blitz_traits::net::Url;
use evolos_protocol::{Area, FromView, Key, MAX_LINK_TEXT, MAX_TEXT, MAX_VIEW, ToView, keys};

use crate::{ENGINE, page::Page, wishes::Wishes};

/// How often a page that moves is drawn.
const MOVING: Duration = Duration::from_millis(33);
/// For one turn of the wheel and for an arrow key.
const TURN: f64 = 110.0;
const LINE: f64 = 48.0;
/// What stays in the window when a key moves the page by a whole one.
const KEPT: u32 = 64;
/// Longer than any page.
const FAR: f64 = 1e9;

/// The page itself on its way.
struct Opening {
    id: u32,
    address: String,
    data: Vec<u8>,
    is_whole: bool,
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
            says: VecDeque::from([FromView::Engine(ENGINE.into())]),
        }
    }
}

/// Pages with another alphabet than UTF-8 are rare and old. Most use one byte
/// for each letter.
fn letters(data: Vec<u8>) -> String {
    String::from_utf8(data)
        .unwrap_or_else(|error| error.into_bytes().into_iter().map(char::from).collect())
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

impl View {
    /// What to tell the program, in order.
    pub fn next_message(&mut self) -> Option<FromView> {
        self.says.pop_front()
    }

    pub fn has_messages(&self) -> bool {
        !self.says.is_empty()
    }

    pub fn take(&mut self, event: ToView, now: Duration) {
        match event {
            ToView::Open { address, .. } => self.open(address),
            ToView::Size { width, height } => self.resize(width, height, now),
            ToView::Shown => self.is_busy = false,
            ToView::Visible(is_visible) => self.is_visible = is_visible,
            ToView::Key { key, .. } => {
                if !self.key(key, now) {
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
                text: "This page can only be read.".into(),
            }),
            // Only programs in a page would ask for the time, and they are off.
            ToView::Started(_) | ToView::Begin | ToView::Parts { .. } | ToView::Value(_) => {}
        }
        if let Some(address) = self.wishes.take_chosen() {
            self.says.push_back(FromView::Open { address });
        }
    }

    fn opening_of(&mut self, id: u32) -> Option<&mut Opening> {
        self.opening.as_mut().filter(|opening| opening.id == id)
    }

    fn open(&mut self, address: String) {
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
        });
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
        let text = letters(opening.data);
        let page = Page::new(&text, address, self.wishes.clone(), self.size, now);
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
    fn key(&mut self, key: Key, now: Duration) -> bool {
        let Some(page) = &mut self.page else {
            return false;
        };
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
    pub fn rest(&self) -> Option<Duration> {
        let is_moving = self.page.as_ref().is_some_and(Page::is_moving);
        (is_moving && self.can_draw()).then_some(MOVING)
    }

    fn can_draw(&self) -> bool {
        self.is_visible && !self.is_busy && self.points() > 0
    }

    /// Draws into the memory that the program shows, if something is new.
    pub fn draw(&mut self, memory: &mut [u32], now: Duration) {
        if !self.can_draw() || memory.len() < self.points() {
            return;
        }
        let Some(page) = &mut self.page else {
            return;
        };
        self.is_changed |= self.wishes.take_changed() || page.is_moving();
        if !self.is_changed {
            return;
        }
        // The answer with missing styles is the next change.
        self.is_changed = false;
        page.arrange(now);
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
            let content = page.content();
            for piece in pieces(&content.text, MAX_TEXT) {
                self.says.push_back(FromView::Text(piece.into()));
            }
            for (text, address) in content.links {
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
