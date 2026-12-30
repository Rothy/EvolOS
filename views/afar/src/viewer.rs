//! The picture of the other screen in the window: when it is drawn, how large, and what
//! the person really has in front of them. It knows no session, so it goes on with the
//! last picture after the end of one.

use alloc::{collections::VecDeque, rc::Rc, vec::Vec};
use core::time::Duration;
use evolos_elements::{fit::surround, style::GROUND};
use evolos_protocol::{Area, FromView, MAX_VIEW, Scene, ToView};
use evolos_remote_sdk::Screen;

use crate::{
    part::{Part, corner_around, corner_at, is_nearly_whole, is_too_large},
    pointer,
};

const ENGINE: &str = concat!("EvolOS screen ", env!("CARGO_PKG_VERSION"));
/// After a new size, the word about the last picture can still arrive, or it never
/// comes. Until then, it could be taken for the word about the next one.
const LATE: Duration = Duration::from_millis(50);

/// What a person can point at: a part of the other screen, with the size of that one.
type Sight = (Rc<Part>, (usize, usize));

/// Whether the program with the window has the memory.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Memory {
    Free,
    /// It looks at the picture.
    Busy,
    /// It has asked for another size meanwhile. This says since when, once known.
    Late(Option<Duration>),
}

pub struct Viewer {
    size: (usize, usize),
    is_visible: bool,
    memory: Memory,
    /// What the person chose: real size, or all of it.
    choice: Option<bool>,
    /// The last [`FromView::RealSize`].
    told: Option<Option<bool>>,
    /// What the memory shows. `None`: everything has to be drawn again.
    part: Option<Rc<Part>>,
    corner: (usize, usize),
    /// The tiles that are newer than the memory.
    changed: Vec<bool>,
    /// The pointer of the other computer, as it is in the memory.
    pointer: Option<(u32, u32)>,
    /// The last place of it that the part has followed.
    followed: Option<(u16, u16)>,
    /// The number of the picture in the memory, and of the last one that was in front of
    /// the person.
    drawn: u32,
    seen: u32,
    drawn_scene: Scene,
    /// The picture that is in front of the person now, with its scene.
    front: Option<(u32, Scene)>,
    /// What the memory shows, and what the person really sees. Both are nothing after a new
    /// size.
    drawn_sight: Option<Sight>,
    sight: Option<Sight>,
    /// The pointer there is that of the person here, who has one already.
    is_led: bool,
    says: VecDeque<FromView>,
}

impl Default for Viewer {
    fn default() -> Viewer {
        Viewer {
            size: (0, 0),
            is_visible: false,
            memory: Memory::Free,
            choice: None,
            told: None,
            part: None,
            corner: (0, 0),
            changed: Vec::new(),
            pointer: None,
            followed: None,
            drawn: 0,
            seen: 0,
            drawn_scene: Scene::default(),
            front: None,
            drawn_sight: None,
            sight: None,
            is_led: false,
            says: VecDeque::from([FromView::Engine(ENGINE.into())]),
        }
    }
}

impl Viewer {
    /// Takes a message of the program with the window.
    pub fn take(&mut self, event: ToView, screen: Option<&Screen>) {
        match event {
            ToView::Size { width, height } => {
                self.size = (width.min(MAX_VIEW) as usize, height.min(MAX_VIEW) as usize);
                self.part = None;
                (self.drawn_sight, self.sight) = (None, None);
                if self.memory == Memory::Busy {
                    self.memory = Memory::Late(None);
                }
            }
            ToView::Shown => {
                if self.memory != Memory::Free && self.is_visible {
                    self.seen = self.drawn;
                    self.front = Some((self.drawn, self.drawn_scene));
                    self.sight.clone_from(&self.drawn_sight);
                }
                self.memory = Memory::Free;
            }
            ToView::Visible(is_visible) => {
                // What was drawn before has to be seen anew.
                if is_visible && !self.is_visible {
                    self.part = None;
                }
                if !is_visible {
                    self.front = None;
                }
                self.is_visible = is_visible;
            }
            ToView::RealSize(is_real) => {
                self.choice = Some(is_real);
                self.part = None;
            }
            ToView::Pointer { x, y, .. } => {
                if let (Some(screen), Ok(x), Ok(y)) = (screen, x.try_into(), y.try_into())
                    && x < self.size.0
                    && y < self.size.1
                {
                    self.go_to(corner_at((x, y), screen.grid().size(), self.size));
                }
            }
            ToView::Check(number) => self.says.push_back(FromView::Alive(number)),
            _ => {}
        }
    }

    fn go_to(&mut self, corner: (usize, usize)) {
        if self.corner != corner {
            self.corner = corner;
            if let Some(Part::Real { .. }) = self.part.as_deref() {
                self.part = None;
            }
        }
    }

    /// These tiles of the other screen are new.
    pub fn changed(&mut self, places: &[u16]) {
        for place in places {
            let place = usize::from(*place);
            if self.changed.len() <= place {
                self.changed.resize(place + 1, false);
            }
            self.changed[place] = true;
        }
    }

    /// The pointer of the other computer has moved. The part follows it.
    fn follow(&mut self, screen: &Screen) {
        let Some(point) = screen
            .pointer()
            .filter(|_| screen.pointer() != self.followed)
        else {
            return;
        };
        self.followed = Some(point);
        // The person here moves it, and the part follows that already.
        if self.is_led {
            return;
        }
        let point = (point.0.into(), point.1.into());
        let size = screen.grid().size();
        self.go_to(corner_around(self.corner, point, size, self.size));
    }

    /// Whether the person sees real size. `None`: there is nothing to choose.
    fn is_real(&self, screen: (usize, usize)) -> Option<bool> {
        is_too_large(screen, self.size).then(|| {
            self.choice
                .unwrap_or_else(|| is_nearly_whole(screen, self.size))
        })
    }

    /// Draws into the memory that the program shows, if something is new. Nothing before
    /// the first whole picture.
    pub fn draw(&mut self, screen: &Screen, memory: &mut [u32], now: Duration) {
        let (width, height) = self.size;
        let points = width * height;
        if let Memory::Late(since) = &mut self.memory
            && now.saturating_sub(*since.get_or_insert(now)) >= LATE
        {
            self.memory = Memory::Free;
        }
        let is_ready = self.is_visible && self.memory == Memory::Free;
        if !is_ready || screen.number() == 0 || points == 0 || memory.len() < points {
            return;
        }
        let window = &mut memory[..points];
        let size = screen.grid().size();
        self.follow(screen);
        // The window may have become larger.
        let least = |corner: usize, size: usize, room: usize| corner.min(size.saturating_sub(room));
        self.corner = (
            least(self.corner.0, size.0, width),
            least(self.corner.1, size.1, height),
        );
        let is_real = self.is_real(size);
        if self.told != Some(is_real) {
            self.told = Some(is_real);
            self.says.push_back(FromView::RealSize(is_real));
        }
        let mut news = Vec::new();
        let is_new = self.part.is_none();
        let part = self.part.get_or_insert_with(|| {
            Rc::new(if is_real == Some(false) {
                Part::whole(size, self.size)
            } else {
                Part::real(size, self.size, self.corner)
            })
        });
        if is_new {
            surround(part.area(), window, width, GROUND);
            part.draw(screen, window, width, part.area());
            self.changed.fill(false);
            news.push(Area {
                x: 0,
                y: 0,
                width: width as u32,
                height: height as u32,
            });
        }
        for (place, is_changed) in self.changed.iter_mut().enumerate() {
            if core::mem::take(is_changed) {
                news.push(part.reached(screen.grid().tile(place)));
            }
        }
        let pointer = screen.pointer().filter(|_| !self.is_led);
        let place = pointer.and_then(|it| part.place(it, size));
        if self.pointer != place {
            let places = [self.pointer, place].into_iter().flatten();
            news.extend(places.map(|place| pointer::area(place).intersection(part.area())));
            self.pointer = place;
        }
        news.retain(|area| !area.is_empty());
        let Some(all) = news.iter().copied().reduce(Area::union) else {
            // Nothing of it is in the window, so the person has the newest picture.
            self.seen = screen.number();
            self.front = Some((self.seen, screen.scene()));
            return;
        };
        if !is_new {
            for area in &news {
                part.draw(screen, window, width, *area);
            }
        }
        if let Some(place) = place {
            pointer::draw(place, window, width, part.area());
        }
        self.drawn_sight = Some((part.clone(), size));
        self.memory = Memory::Busy;
        (self.drawn, self.drawn_scene) = (screen.number(), screen.scene());
        self.says.push_back(FromView::Drawn {
            width: width as u32,
            height: height as u32,
            area: all,
        });
    }

    /// The number of the last picture that was in front of the person.
    pub fn seen(&self) -> u32 {
        self.seen
    }

    /// The picture that is in front of the person now, with its scene. `None` as soon as
    /// something covers the view.
    pub fn front(&self) -> Option<(u32, Scene)> {
        self.front
    }

    /// Whether anybody sees the view.
    pub fn is_visible(&self) -> bool {
        self.is_visible
    }

    /// The point of the other screen that the person sees at this place of the window, not
    /// the one that comes with the next picture. The second value is `false` if there is
    /// none, and the point is the nearest one. `None` after a new size.
    pub fn there(&self, place: (i32, i32)) -> Option<((u32, u32), bool)> {
        let (part, screen) = self.sight.as_ref()?;
        Some(part.there(place, *screen))
    }

    /// Whether the person here moves the pointer there. Then it is not drawn a second time,
    /// and the part does not follow it, or both would chase each other.
    pub fn lead(&mut self, is_led: bool) {
        self.is_led = is_led;
    }

    pub fn is_led(&self) -> bool {
        self.is_led
    }

    /// Something else for the program with the window.
    pub fn say(&mut self, message: FromView) {
        self.says.push_back(message);
    }

    /// How long [`Viewer::draw`] has to wait, if nothing else happens.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        match self.memory {
            Memory::Late(Some(since)) => Some((since + LATE).saturating_sub(now)),
            _ => None,
        }
    }

    /// The next message to the program with the window.
    pub fn next_message(&mut self) -> Option<FromView> {
        self.says.pop_front()
    }
}

#[cfg(test)]
mod tests;
