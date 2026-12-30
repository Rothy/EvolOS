//! What somebody does here with mouse and keyboard of another computer, on its way to the
//! window: docs/adr/0073-operate-another-evolos.md
//!
//! The window gets one after the other and answers each one. So a person here who takes
//! over, or who ends it, has at most one of them still before them.
//!
//! No letter arrives here after a click or a key that did nothing: the view far away holds
//! them back until it has the answer. So nothing here has to know what a letter was for.

use alloc::collections::VecDeque;
use core::time::Duration;
use evolos_protocol::{Hand, Missed, ShowRequest, WindowEvent};

/// Most that wait for the window. The rest is dropped.
const MOST: usize = 256;
/// The place of a held button comes each half second. After so long without it, nobody knows
/// whether it is still down.
const LOST: Duration = Duration::from_secs(2);
/// So long nobody takes small movements of the mouse here for a hand.
const RECENT: Duration = Duration::from_secs(2);

/// Everything up to this number is done, and why one of them did nothing.
pub type Answer = (u32, Option<Missed>);

/// The newest number and the first reason. What came after that one was made for what it
/// would have done, so it is what the person has to do again.
pub fn join(before: Option<Answer>, (count, missed): Answer) -> Answer {
    let before = before.and_then(|(_, missed)| missed);
    (count, before.or(missed))
}

/// The button far away, by what has arrived.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Button {
    #[default]
    Up,
    /// Its place came at this time.
    Down(Duration),
    /// It does nothing until it was up once.
    Spent,
    /// The same, but nobody far away has heard of it yet.
    Lost,
}

enum Waiting {
    Hand {
        count: u32,
        scene: u64,
        moved: bool,
        hand: Hand,
        /// What a person would miss if nothing came of it.
        missed: Option<Missed>,
    },
    /// Was dropped. It says so when everything before it has an answer.
    Done(Answer),
    /// This display lets the button go.
    LetGo,
}

#[derive(Default)]
pub struct Far {
    row: VecDeque<Waiting>,
    /// What the window has to answer, in this order. `None`: nobody far away waits for that
    /// answer.
    given: VecDeque<Option<Answer>>,
    button: Button,
    /// Whether the button is down for the window.
    is_held: bool,
    /// The window heard that it was let go. Before the next press, it has to hear that it
    /// was up, also if that was dropped on the way.
    is_let_go: bool,
    /// A key did not fit into the row. A text with a hole is worse than one that ends, so no
    /// other one gets in until the window has done everything.
    loses_keys: bool,
    /// The last number that the window got.
    last: u32,
    /// When the last one came that was not dropped for a hand here.
    came: Option<Duration>,
    answer: Option<Answer>,
}

impl Far {
    /// Something came from far away. `is_here`: a hand here goes before it. `is_on_sign`: a
    /// click there is only for people here, so the pointer just goes there.
    pub fn hear(&mut self, request: ShowRequest, is_here: bool, is_on_sign: bool, now: Duration) {
        let ShowRequest::Hand {
            count,
            scene,
            moved,
            mut hand,
        } = request;
        let is_full = self.row.len() >= MOST;
        let was = self.button;
        let is_down = matches!(was, Button::Down(_));
        let mut missed = None;
        match hand {
            Hand::Key(_) => missed = Some(Missed::Key),
            Hand::Wheel(_) => {}
            Hand::Pointer {
                x,
                y,
                pressed: true,
            } => {
                if was == Button::Up {
                    let is_dropped = is_here || is_full;
                    self.button = if is_dropped || is_on_sign {
                        Button::Spent
                    } else {
                        Button::Down(now)
                    };
                    if is_on_sign {
                        let pressed = false;
                        hand = Hand::Pointer { x, y, pressed };
                    } else {
                        missed = Some(Missed::Click);
                    }
                } else if is_down {
                    self.button = Button::Down(now);
                }
            }
            Hand::Pointer { pressed: false, .. } => {
                self.button = Button::Up;
                missed = is_down.then_some(Missed::Click);
            }
            Hand::LetGo if was == Button::Up => {}
            Hand::LetGo => self.button = Button::Spent,
        }
        if is_here {
            return self.drop((count, Some(Missed::HandThere)));
        }
        self.came = Some(now);
        let does_nothing = match hand {
            Hand::Pointer { pressed: true, .. } => matches!(was, Button::Spent | Button::Lost),
            Hand::LetGo => !is_down,
            _ => false,
        };
        if was == Button::Lost
            && let Hand::Pointer { pressed, .. } = hand
        {
            if pressed {
                self.button = Button::Spent;
            }
            return self.drop((count, Some(Missed::Click)));
        }
        if does_nothing {
            return self.drop((count, None));
        }
        if let Hand::Key(_) = hand {
            let is_done = self.row.is_empty() && self.given.is_empty();
            self.loses_keys = is_full || self.loses_keys && !is_done;
            if self.loses_keys {
                return self.drop((count, missed));
            }
        }
        if is_full {
            // Its end could be what gets lost here.
            if is_down {
                self.row.push_back(Waiting::LetGo);
            }
            if let Button::Down(_) = self.button {
                self.button = Button::Lost;
            }
            return self.drop((count, missed));
        }
        self.row.push_back(Waiting::Hand {
            count,
            scene,
            moved,
            hand,
            missed,
        });
    }

    fn drop(&mut self, mut answer: Answer) {
        if let Some(Waiting::Done(before)) = self.row.back() {
            answer = join(Some(*before), answer);
            self.row.pop_back();
        }
        self.row.push_back(Waiting::Done(answer));
        self.settle();
    }

    /// Says what is done, but never before the answer to an older one.
    fn settle(&mut self) {
        while self.given.is_empty()
            && let Some(Waiting::Done(answer)) = self.row.front()
        {
            self.answer = Some(join(self.answer, *answer));
            self.row.pop_front();
        }
    }

    /// Lets the button go if nobody has said for too long that it is down.
    pub fn tick(&mut self, now: Duration) {
        if self.rest(now) == Some(Duration::ZERO) {
            self.button = Button::Lost;
            self.row.push_back(Waiting::LetGo);
        }
    }

    /// How long [`Far::tick`] can wait.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        match self.button {
            Button::Down(came) => Some((came + LOST).saturating_sub(now)),
            _ => None,
        }
    }

    /// Whether a small movement of the mouse here would be in the way.
    pub fn is_busy(&self, now: Duration) -> bool {
        let is_recent = |came| now.saturating_sub(came) < RECENT;
        self.is_held || !self.row.is_empty() || self.came.is_some_and(is_recent)
    }

    /// The next one for the window. To let go, nobody waits for an answer.
    pub fn next(&mut self) -> Option<WindowEvent> {
        if self.is_let_go
            && self.given.is_empty()
            && let Some(Waiting::Hand { scene, hand, .. }) = self.row.front()
            && let Hand::Pointer {
                x,
                y,
                pressed: true,
            } = *hand
        {
            self.is_let_go = false;
            self.given.push_back(None);
            return Some(WindowEvent::Far {
                count: self.last,
                scene: *scene,
                moved: false,
                hand: Hand::Pointer {
                    x,
                    y,
                    pressed: false,
                },
            });
        }
        let (count, scene, moved, hand, answer) = match *self.row.front()? {
            Waiting::LetGo => (self.last, 0, false, Hand::LetGo, None),
            Waiting::Hand {
                count,
                scene,
                moved,
                hand,
                missed,
            } if self.given.is_empty() || hand == Hand::LetGo => {
                (count, scene, moved, hand, Some((count, missed)))
            }
            _ => return None,
        };
        self.row.pop_front();
        self.given.push_back(answer);
        self.last = count;
        match hand {
            Hand::Pointer { pressed, .. } => (self.is_held, self.is_let_go) = (pressed, false),
            Hand::LetGo => (self.is_held, self.is_let_go) = (false, true),
            Hand::Key(_) | Hand::Wheel(_) => {}
        }
        Some(WindowEvent::Far {
            count,
            scene,
            moved,
            hand,
        })
    }

    /// The window is done with the oldest one that it got. It counts nothing itself.
    pub fn took(&mut self, missed: Option<Missed>) {
        if let Some(Some((count, _))) = self.given.pop_front() {
            self.answer = Some(join(self.answer, (count, missed)));
        }
        self.settle();
    }

    /// What the one far away has to hear.
    pub fn take_answer(&mut self) -> Option<Answer> {
        self.answer.take()
    }

    /// Somebody here uses mouse or keyboard. Before anything of that, the window hears that
    /// the button is up.
    pub fn give_way(&mut self) {
        self.came = None;
        self.clear(Some(Missed::HandThere));
    }

    /// Nothing that waits happens any more.
    fn clear(&mut self, reason: Option<Missed>) {
        let mut all = None;
        for waiting in self.row.drain(..) {
            all = match waiting {
                Waiting::Hand { count, missed, .. } => Some(join(all, (count, reason.or(missed)))),
                Waiting::Done(answer) => Some(join(all, answer)),
                Waiting::LetGo => all,
            };
        }
        if self.is_held {
            self.row.push_back(Waiting::LetGo);
        }
        if let Button::Down(_) = self.button {
            let is_click = |answer: &Answer| answer.1 == Some(Missed::Click);
            let is_told = reason.is_some() || [all, self.answer].iter().flatten().any(is_click);
            self.button = if is_told { Button::Spent } else { Button::Lost };
        }
        if let Some(answer) = all {
            self.drop(answer);
        }
    }

    /// The window will never answer, and a new one knows of no button.
    pub fn window_is_gone(&mut self) {
        (self.is_held, self.is_let_go) = (false, false);
        let given = self.given.drain(..).flatten();
        let before = given.fold(self.answer, |all, answer| Some(join(all, answer)));
        self.answer = before;
        self.clear(None);
    }

    /// Nobody operates this computer any more, so nobody hears an answer.
    pub fn end(&mut self) {
        self.clear(None);
        self.row.retain(|waiting| matches!(waiting, Waiting::LetGo));
        self.given.iter_mut().for_each(|answer| *answer = None);
        self.answer = None;
        self.came = None;
        self.loses_keys = false;
        self.button = Button::Up;
    }
}
