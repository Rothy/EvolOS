//! Mouse and keyboard of the person here on their way to the other computer:
//! docs/adr/0073-operate-another-evolos.md
//!
//! It decides which picture the person saw, what still leaves while the connection is slow,
//! and when a button is let go. All places are points of the other screen already.

use alloc::collections::VecDeque;
use core::time::Duration;
use evolos_protocol::{Hand, Hands, Key, Missed, Scene, keys};
use evolos_remote_sdk::{Error, HELD, MOST_WAITING, SEEN, SEEN_CARD, SLOW};

/// A point of the other screen.
pub type Place = (u32, u32);

/// One that leaves: its number, the picture that the person saw, and what they did.
pub type Leaving = (u32, u32, Hand);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Button {
    #[default]
    Up,
    /// This press has left, or leaves with the next bytes.
    Down,
    /// It does nothing until it is up. `is_known`: the other side has heard of it, and has
    /// to hear that it is up again.
    Spent { is_known: bool },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// It writes, or does no harm anywhere, so it waits for a slow connection.
    Letter,
    Aimed,
    Press,
    /// The end of a press. It always leaves if that one did.
    End,
    /// A movement, or the place of a held button.
    Place,
    Wheel,
}

/// Waits until the connection takes more.
struct Waiting {
    kind: Kind,
    hand: Hand,
    picture: u32,
    since: Duration,
}

/// Has left, and has no answer yet.
struct Sent {
    count: u32,
    kind: Kind,
    since: Duration,
}

/// A picture that came in front of the person.
struct Front {
    number: u32,
    scene: Scene,
    since: Duration,
    /// When the first picture with this scene came.
    scene_since: Duration,
}

impl Front {
    /// Whether the person can mean it by now.
    fn is_seen(&self, now: Duration) -> bool {
        now >= self.since + SEEN && (!self.scene.asks || now >= self.scene_since + SEEN_CARD)
    }
}

#[derive(Default)]
pub struct Operating {
    fronts: VecDeque<Front>,
    row: VecDeque<Waiting>,
    /// Only the newest place counts. It waits until nothing else has to be answered.
    place: Option<Place>,
    button: Button,
    /// The last place that left, and when.
    left: Option<(Place, Duration)>,
    count: u32,
    sent: VecDeque<Sent>,
    /// The last key wrote, so a space after it writes as well.
    writes: bool,
    /// For the next answer.
    missed: Option<Missed>,
    is_hand_there: bool,
    /// The last click or key that did nothing, until another one worked.
    last_missed: Option<Missed>,
    /// It has to be said once more.
    is_missed_again: bool,
    told: Hands,
}

impl Operating {
    /// This picture is in front of the person now. `None`: something covers the view.
    pub fn in_front(&mut self, front: Option<(u32, Scene)>, now: Duration) {
        let Some((number, scene)) = front else {
            return self.fronts.clear();
        };
        let last = self.fronts.back();
        if last.is_some_and(|last| last.number == number) {
            return;
        }
        let last = last.filter(|last| last.scene.number == scene.number);
        let scene_since = last.map_or(now, |last| last.scene_since);
        self.fronts.push_back(Front {
            number,
            scene,
            since: now,
            scene_since,
        });
        self.seen(now);
    }

    /// The newest picture that the person can mean by now, and 0 if there is none.
    fn seen(&mut self, now: Duration) -> u32 {
        let seen = self.fronts.iter().rposition(|front| front.is_seen(now));
        let Some(seen) = seen else {
            return 0;
        };
        self.fronts.drain(..seen);
        self.fronts[0].number
    }

    fn push(&mut self, kind: Kind, hand: Hand, now: Duration) {
        let picture = self.seen(now);
        self.row.push_back(Waiting {
            kind,
            hand,
            picture,
            since: now,
        });
    }

    /// A movement that still waits goes before whatever happens at its place.
    fn push_place(&mut self, now: Duration) {
        if let Some((x, y)) = self.place.take() {
            let pressed = self.button == Button::Down;
            self.push(Kind::Place, Hand::Pointer { x, y, pressed }, now);
        }
    }

    pub fn key(&mut self, key: Key, now: Duration) {
        let is_space = key.usage == keys::SPACE && self.writes;
        self.writes = !key.is_aimed() || is_space;
        if !self.is_slow(now) {
            self.push_place(now);
        }
        if self.writes {
            let letters = self.row.iter().filter(|it| it.kind == Kind::Letter);
            if letters.count() < MOST_WAITING {
                self.push(Kind::Letter, Hand::Key(key), now);
            }
        } else if !self.is_slow(now) {
            self.push(Kind::Aimed, Hand::Key(key), now);
        }
    }

    pub fn wheel(&mut self, steps: i32, now: Duration) {
        if self.is_slow(now) {
            return;
        }
        self.push_place(now);
        if let Some(last) = self.row.back_mut()
            && let Hand::Wheel(before) = &mut last.hand
        {
            *before = before.saturating_add(steps);
            return;
        }
        self.push(Kind::Wheel, Hand::Wheel(steps), now);
    }

    /// The mouse of the person. `place`: where it is on the other screen, or the nearest
    /// place there. `is_on_picture`: whether it is really there. `None`: nobody knows,
    /// because the window has just changed its size.
    pub fn point(
        &mut self,
        place: Option<Place>,
        is_on_picture: bool,
        pressed: bool,
        now: Duration,
    ) {
        match (self.button, pressed) {
            (Button::Up, true) => {
                self.writes = false;
                let place = place.filter(|_| is_on_picture);
                let Some((x, y)) = place.filter(|_| !self.is_slow(now)) else {
                    self.button = Button::Spent { is_known: false };
                    if place.is_none() && is_on_picture {
                        self.miss(Missed::Click);
                    }
                    return;
                };
                self.push_place(now);
                self.button = Button::Down;
                self.push(Kind::Press, Hand::Pointer { x, y, pressed }, now);
            }
            (Button::Up, false) => {
                if is_on_picture {
                    self.go_to(place);
                }
            }
            (Button::Down, true) => self.go_to(place),
            (Button::Down, false) => {
                self.push_place(now);
                self.button = Button::Up;
                self.push_end(place, now);
            }
            (Button::Spent { .. }, true) => {}
            (Button::Spent { is_known }, false) => {
                self.button = Button::Up;
                if is_known {
                    self.push_end(place.filter(|_| is_on_picture), now);
                }
            }
        }
    }

    /// It has to arrive in any case, so without a place it is the last one.
    fn push_end(&mut self, place: Option<Place>, now: Duration) {
        let presses = self.row.iter().rev().find_map(|it| match it.hand {
            Hand::Pointer { x, y, .. } => Some((x, y)),
            _ => None,
        });
        let last = presses.or(self.left.map(|(place, _)| place));
        let Some((x, y)) = place.or(last) else {
            return;
        };
        let pressed = false;
        self.push(Kind::End, Hand::Pointer { x, y, pressed }, now);
    }

    fn go_to(&mut self, place: Option<Place>) {
        if place.is_some() && (place != self.left.map(|(place, _)| place) || self.place.is_some()) {
            self.place = place;
        }
    }

    /// Something covers the view, or the person has left it. That is no end of a click.
    pub fn leave(&mut self, now: Duration) {
        self.place = None;
        if self.button == Button::Down {
            self.button = Button::Spent { is_known: true };
            self.push(Kind::End, Hand::LetGo, now);
        }
    }

    /// The view is not for the other computer now. A button that goes down meanwhile is not
    /// for it either.
    pub fn ignore(&mut self, pressed: bool) {
        self.button = match (self.button, pressed) {
            (Button::Up, true) => Button::Spent { is_known: false },
            (Button::Spent { is_known: false }, false) => Button::Up,
            (button, _) => button,
        };
    }

    /// Whether the button is down there because of this person.
    pub fn is_held(&self) -> bool {
        self.button == Button::Down
    }

    pub fn is_hand_there(&self) -> bool {
        self.is_hand_there
    }

    /// The oldest one that left has no answer for too long.
    fn waits(&self, now: Duration) -> bool {
        let oldest = self.sent.front();
        oldest.is_some_and(|sent| now >= sent.since + SLOW)
    }

    /// The same, or the connection takes nothing.
    fn is_slow(&self, now: Duration) -> bool {
        let oldest = self.row.front();
        self.waits(now) || oldest.is_some_and(|waiting| now >= waiting.since + SLOW)
    }

    /// Clicks and aimed keys never leave late. A press takes everything up to its end with
    /// it.
    fn drop_late(&mut self, now: Duration) {
        let waits = self.waits(now);
        let mut is_dropped = false;
        self.row.retain(|it| {
            let is_late = waits || now >= it.since + SLOW;
            let is_of_press = is_dropped && matches!(it.kind, Kind::Place | Kind::End);
            match it.kind {
                Kind::Letter => true,
                Kind::Press => {
                    is_dropped = is_late;
                    !is_late
                }
                Kind::End => {
                    is_dropped = false;
                    !is_of_press
                }
                Kind::Aimed | Kind::Wheel | Kind::Place => !is_late && !is_of_press,
            }
        });
        // Its end has not come yet.
        if is_dropped {
            self.button = Button::Spent { is_known: false };
            self.place = None;
        }
    }

    /// The next one that leaves. Only while the connection takes more.
    pub fn next(&mut self, now: Duration) -> Option<Leaving> {
        self.drop_late(now);
        // Only letters wait, and the end of a press goes past them.
        let next = if self.waits(now) {
            self.row.iter().position(|it| it.kind != Kind::Letter)
        } else {
            (!self.row.is_empty()).then_some(0)
        };
        if let Some(next) = next.and_then(|at| self.row.remove(at)) {
            return Some(self.leaves(next.kind, next.picture, next.hand, now));
        }
        let pressed = self.button == Button::Down;
        let is_due = pressed && self.held_rest(now) == Some(Duration::ZERO);
        let place = if is_due {
            self.place.or(self.left.map(|(place, _)| place))
        } else {
            self.place.filter(|_| self.sent.is_empty())
        };
        let (x, y) = place?;
        self.place = None;
        let picture = self.seen(now);
        let hand = Hand::Pointer { x, y, pressed };
        Some(self.leaves(Kind::Place, picture, hand, now))
    }

    fn leaves(&mut self, kind: Kind, picture: u32, hand: Hand, now: Duration) -> Leaving {
        self.count += 1;
        self.sent.push_back(Sent {
            count: self.count,
            kind,
            since: now,
        });
        if let Hand::Pointer { x, y, .. } = hand {
            self.left = Some(((x, y), now));
        }
        (self.count, picture, hand)
    }

    fn held_rest(&self, now: Duration) -> Option<Duration> {
        let (_, left) = self.left.filter(|_| self.is_held())?;
        Some((left + HELD).saturating_sub(now))
    }

    pub fn missed(&mut self, missed: Missed) {
        self.missed = Some(missed);
    }

    /// Everything up to this number is done. Fails if it never left.
    pub fn took(&mut self, count: u32) -> Result<(), Error> {
        if count > self.count {
            return Err(Error::Broken);
        }
        let mut has_worked = false;
        while let Some(sent) = self.sent.pop_front_if(|sent| sent.count <= count) {
            has_worked |= matches!(sent.kind, Kind::Letter | Kind::Aimed | Kind::Press);
        }
        match self.missed.take() {
            // The person reads that somebody is there.
            Some(Missed::HandThere) => {}
            Some(missed) => self.miss(missed),
            None if has_worked => self.last_missed = None,
            None => {}
        }
        Ok(())
    }

    fn miss(&mut self, missed: Missed) {
        self.last_missed = Some(missed);
        self.is_missed_again = true;
    }

    pub fn hand_there(&mut self, is_there: bool) {
        self.is_hand_there = is_there;
        // What they do there counts now, and not an old click.
        if is_there {
            self.last_missed = None;
        }
    }

    /// How it goes, if the person has to hear something new.
    pub fn news(&mut self, now: Duration) -> Option<Hands> {
        let state = match self.last_missed {
            _ if self.is_hand_there => Hands::HandThere,
            _ if self.is_slow(now) => Hands::Slow,
            Some(Missed::Click) => Hands::MissedClick,
            Some(Missed::Key) => Hands::MissedKey,
            Some(Missed::HandThere) | None => Hands::Fine,
        };
        let is_missed = matches!(state, Hands::MissedClick | Hands::MissedKey);
        let is_again = is_missed && self.is_missed_again;
        self.is_missed_again &= !is_missed;
        let is_new = self.told != state || is_again;
        self.told = state;
        is_new.then_some(state)
    }

    /// Until then, nothing has to be done if nothing happens.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        let slow = self.sent.front().map(|sent| sent.since + SLOW);
        let slow = slow.filter(|slow| *slow > now).map(|slow| slow - now);
        [slow, self.held_rest(now)].into_iter().flatten().min()
    }
}

#[cfg(test)]
mod tests;
