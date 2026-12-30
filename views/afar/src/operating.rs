//! Mouse and keyboard of the person here on their way to the other computer:
//! docs/adr/0073-operate-another-evolos.md
//!
//! It decides which picture the person saw, what still leaves while the connection is slow,
//! when a button is let go, and what is lost together with a click or a key that did
//! nothing. All places are points of the other screen already.
//!
//! What a person writes goes where their last click or Tab led. If nothing came of that, a
//! password would end up in clear text in another field. So nothing that writes leaves
//! before each click and each aimed key has its answer, and after one that was lost, letters
//! are lost as well, until another one worked. Only this side can do that: it alone knows
//! what it dropped itself, and what the person did before they heard of it.

use alloc::{collections::VecDeque, vec::Vec};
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
    /// It writes, or does no harm anywhere.
    Letter,
    /// It writes or presses something, and only the window there knows which of both.
    Space,
    /// All other keys that [`Key::is_aimed`] names.
    Aimed,
    Press,
    /// The end of a press. It always leaves if that one did.
    End,
    Place,
    /// The place of a held button.
    Held,
    Wheel,
}

impl Kind {
    fn of(key: Key) -> Kind {
        match key.usage {
            keys::SPACE => Kind::Space,
            _ if key.is_aimed() => Kind::Aimed,
            _ => Kind::Letter,
        }
    }

    fn can_write(self) -> bool {
        matches!(self, Kind::Letter | Kind::Space)
    }

    /// It does something only where the last click or key led.
    fn is_key(self) -> bool {
        self.can_write() || self == Kind::Aimed
    }

    /// The window there can refuse it.
    fn is_open(self) -> bool {
        matches!(self, Kind::Space | Kind::Aimed | Kind::Press | Kind::End)
    }
}

/// Waits until the connection takes more.
struct Waiting {
    kind: Kind,
    hand: Hand,
    picture: u32,
    since: Duration,
    /// How many the person had made by then. What belongs to a press has its number.
    made: u32,
    /// It belongs to what the person writes, so it waits for a slow connection.
    can_wait: bool,
}

/// Has left, and has no answer yet.
struct Sent {
    count: u32,
    kind: Kind,
    since: Duration,
    made: u32,
    can_wait: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Loss {
    Click,
    Key,
    /// A space that should press something. Only after this, another one can make up for it.
    /// After all others it could just write, into the wrong field.
    Space,
    /// It is not clear what else was lost, or somebody there may have clicked elsewhere.
    Part,
    /// Only letters, because too many waited. The place is still the right one, so the next
    /// ones count as soon as the person knows of the hole.
    Hole,
}

/// Something did nothing. Until it is made up for, no letter counts.
#[derive(Clone, Copy)]
struct Lost {
    loss: Loss,
    /// It never left, because the connection is slow.
    is_dropped: bool,
    /// How many the person had made by then.
    since: u32,
    /// The same when they heard of it.
    told: Option<u32>,
}

impl Lost {
    /// Whether this one makes up for it, if something comes of it. A click says by itself
    /// where the person wants to go. A key does so only if they knew what was lost.
    fn is_made_up_by(&self, kind: Kind, made: u32) -> bool {
        let is_told = self.told.is_some_and(|told| made > told);
        match kind {
            Kind::Press if self.loss != Loss::Hole => made > self.since,
            Kind::Press | Kind::Aimed => is_told,
            Kind::Space => is_told && matches!(self.loss, Loss::Space | Loss::Hole),
            Kind::Letter => is_told && self.loss == Loss::Hole,
            Kind::End | Kind::Place | Kind::Held | Kind::Wheel => false,
        }
    }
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
    /// The number of the last press, see [`Waiting::made`].
    press: u32,
    /// That press has left, and its end has not.
    is_pressed_there: bool,
    /// The last place that left, and when.
    left: Option<(Place, Duration)>,
    count: u32,
    sent: VecDeque<Sent>,
    /// The connection took more at this time.
    asked: Duration,
    made: u32,
    /// The person writes something, so a space after it writes as well.
    writes: bool,
    /// For the next answer.
    missed: Option<Missed>,
    is_hand_there: bool,
    /// Until it is made up for.
    lost: Option<Lost>,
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
        self.made += 1;
        if kind == Kind::Press {
            self.press = self.made;
        }
        let is_of_press = matches!(kind, Kind::End | Kind::Held);
        self.row.push_back(Waiting {
            kind,
            hand,
            picture,
            since: now,
            made: if is_of_press { self.press } else { self.made },
            can_wait: kind == Kind::Letter,
        });
    }

    /// A movement that still waits goes before whatever happens at its place.
    fn push_place(&mut self, now: Duration) {
        if let Some((x, y)) = self.place.take() {
            let pressed = self.button == Button::Down;
            let kind = if pressed { Kind::Held } else { Kind::Place };
            self.push(kind, Hand::Pointer { x, y, pressed }, now);
        }
    }

    pub fn key(&mut self, key: Key, now: Duration) {
        let kind = Kind::of(key);
        // Without the Tab, what comes next would be written into the field before it. It
        // presses nothing, and the other side still looks whether it means the same.
        let is_between = matches!(key.usage, keys::SPACE | keys::TAB) && self.writes;
        let can_wait = kind == Kind::Letter || is_between;
        let writes = match key.usage {
            keys::SPACE => is_between,
            _ if key.is_aimed() || is_shortcut(key) => false,
            _ => self.writes || writes(key),
        };
        // Nothing of what is lost here leads anywhere.
        self.writes = false;
        if self.is_hand_there {
            // The person reads that it waits. Meanwhile, somebody there can click elsewhere.
            return self.lose(Loss::Part, self.made, false);
        }
        if self.is_lost_too(kind) {
            return;
        }
        let is_slow = self.is_slow(now);
        if !is_slow {
            self.push_place(now);
        }
        let waiting = self.row.iter().filter(|it| it.can_wait).count();
        if can_wait && waiting >= MOST_WAITING {
            self.lose(Loss::Hole, self.made, true);
        } else if can_wait || !(is_slow || self.has_hole()) {
            self.push(kind, Hand::Key(key), now);
            if let Some(last) = self.row.back_mut() {
                last.can_wait = can_wait;
            }
            self.writes = writes;
        } else if kind == Kind::Space {
            self.lose(Loss::Space, self.made, true);
        } else {
            self.lose(Loss::Key, self.made, true);
        }
    }

    /// Whether this key goes with what was lost before it.
    fn is_lost_too(&mut self, kind: Kind) -> bool {
        let Some(lost) = self.lost.filter(|lost| !self.is_made_up(lost)) else {
            return false;
        };
        let is_told = lost.told.is_some();
        match (lost.loss, kind) {
            (Loss::Hole, Kind::Aimed) => false,
            (Loss::Hole, _) => !is_told,
            (Loss::Space, Kind::Aimed) if !is_told => {
                self.lose(Loss::Key, self.made, lost.is_dropped);
                true
            }
            (Loss::Space, Kind::Space) | (_, Kind::Aimed) => !is_told,
            _ => true,
        }
    }

    /// Whether what makes up for it is on its way.
    fn is_made_up(&self, lost: &Lost) -> bool {
        let sent = self.sent.iter().map(|it| (it.kind, it.made));
        let row = self.row.iter().map(|it| (it.kind, it.made));
        let mut all = sent.chain(row);
        all.any(|(kind, made)| lost.is_made_up_by(kind, made))
    }

    /// Letters are missing, and the person does not know yet.
    fn has_hole(&self) -> bool {
        let is_new = |lost: Lost| lost.loss == Loss::Hole && lost.told.is_none();
        self.lost.is_some_and(is_new)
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
                let is_slow = self.is_slow(now);
                let place = place.filter(|_| is_on_picture);
                let Some((x, y)) = place.filter(|_| !is_slow) else {
                    self.button = Button::Spent { is_known: false };
                    if is_on_picture {
                        self.lose(Loss::Click, self.made, is_slow);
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
            self.lose(Loss::Click, self.press, false);
            self.drop_keys_after(self.press);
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
        let is_stuck = |it: &Waiting| now >= it.since.max(self.asked) + SLOW;
        self.waits(now) || oldest.is_some_and(is_stuck)
    }

    /// Whether what writes has to wait, because it is not clear yet where it would go.
    fn is_open(&self) -> bool {
        self.is_pressed_there || self.sent.iter().any(|it| it.kind.is_open())
    }

    /// Clicks and aimed keys never leave late. A press takes everything up to its end with
    /// it.
    fn drop_late(&mut self, now: Duration) {
        let waits = self.waits(now);
        let mut is_dropped = false;
        let mut lost = Vec::new();
        self.row.retain(|it| {
            let is_late = waits || now >= it.since + SLOW;
            let is_of_press = is_dropped && matches!(it.kind, Kind::Held | Kind::End);
            match it.kind {
                Kind::Letter => true,
                Kind::Space | Kind::Aimed if it.can_wait || !is_late => true,
                Kind::Space => {
                    lost.push((Loss::Space, it.made));
                    false
                }
                Kind::Aimed => {
                    lost.push((Loss::Key, it.made));
                    false
                }
                Kind::Press => {
                    is_dropped = is_late;
                    if is_late {
                        lost.push((Loss::Click, it.made));
                    }
                    !is_late
                }
                Kind::End => {
                    is_dropped = false;
                    !is_of_press
                }
                Kind::Wheel | Kind::Place | Kind::Held => !is_late && !is_of_press,
            }
        });
        for (loss, made) in lost {
            self.lose(loss, made, true);
            self.drop_keys_after(made);
        }
        // Its end has not come yet.
        if is_dropped {
            self.button = Button::Spent { is_known: false };
            self.place = None;
        }
    }

    /// The next one that leaves. Only while the connection takes more.
    pub fn next(&mut self, now: Duration) -> Option<Leaving> {
        self.asked = now;
        self.drop_late(now);
        let next = self.next_in_row(now).and_then(|at| self.row.remove(at));
        let next = next.or_else(|| self.next_place(now))?;
        Some(self.leaves(next, now))
    }

    fn next_in_row(&self, now: Duration) -> Option<usize> {
        let front = self.row.front()?.kind;
        // A click chooses something only at its end, so no key overtakes that.
        let has_to_wait = match front {
            Kind::Letter | Kind::Space => self.waits(now) || self.is_open(),
            Kind::Aimed => self.waits(now) || self.is_pressed_there,
            _ => false,
        };
        if !has_to_wait {
            return Some(0);
        }

        // The end of a press goes past what waits, but nothing goes past another press.
        let next = self.row.iter().position(|it| !it.kind.is_key())?;
        (self.row[next].kind != Kind::Press).then_some(next)
    }

    fn next_place(&mut self, now: Duration) -> Option<Waiting> {
        let pressed = self.button == Button::Down;
        let is_due = self.held_rest(now) == Some(Duration::ZERO);
        let place = if is_due {
            self.place.or(self.left.map(|(place, _)| place))
        } else {
            // Before its press has left, it would be one itself.
            let can_leave = self.sent.is_empty() && pressed == self.is_pressed_there;
            self.place.filter(|_| can_leave)
        };
        let (x, y) = place?;
        self.place = None;
        Some(Waiting {
            kind: if pressed { Kind::Held } else { Kind::Place },
            hand: Hand::Pointer { x, y, pressed },
            picture: self.seen(now),
            since: now,
            made: if pressed { self.press } else { 0 },
            can_wait: false,
        })
    }

    fn leaves(&mut self, next: Waiting, now: Duration) -> Leaving {
        self.count += 1;
        self.sent.push_back(Sent {
            count: self.count,
            kind: next.kind,
            since: now,
            made: next.made,
            can_wait: next.can_wait,
        });
        match next.kind {
            Kind::Press => self.is_pressed_there = true,
            Kind::End => self.is_pressed_there = false,
            _ => {}
        }
        if let Hand::Pointer { x, y, .. } = next.hand {
            self.left = Some(((x, y), now));
        }
        (self.count, next.picture, next.hand)
    }

    fn held_rest(&self, now: Duration) -> Option<Duration> {
        let is_held = self.is_held() && self.is_pressed_there;
        let (_, left) = self.left.filter(|_| is_held)?;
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
        let mut last = 0;
        let mut is_made_up = false;
        let (mut has_press, mut has_key, mut has_space, mut has_letter) =
            (false, false, false, false);
        while let Some(sent) = self.sent.pop_front_if(|sent| sent.count <= count) {
            let lost = self.lost.as_ref();
            is_made_up |= lost.is_some_and(|lost| lost.is_made_up_by(sent.kind, sent.made));
            match sent.kind {
                Kind::Press | Kind::Held | Kind::End => has_press = true,
                Kind::Aimed => has_key = true,
                Kind::Space if !sent.can_wait => has_space = true,
                Kind::Space | Kind::Letter => has_letter = true,
                // They overtake letters.
                Kind::Place | Kind::Wheel => continue,
            }
            last = last.max(sent.made);
        }

        // One answer can be for several of them. Then the worst counts.
        let loss = match self.missed.take() {
            None => None,
            Some(Missed::Click) => Some(Loss::Click),
            Some(Missed::Key) if has_key => Some(Loss::Key),
            Some(Missed::Key) if has_space => Some(Loss::Space),
            Some(Missed::Key) => Some(Loss::Part),
            Some(Missed::HandThere) => {
                let is_lost = has_press || has_key || has_space || has_letter;
                is_lost.then_some(Loss::Part)
            }
        };
        match loss {
            Some(loss) => {
                self.lose(loss, last, false);
                // All keys before it have left before it.
                self.drop_keys_after(0);
            }
            None if is_made_up => self.lost = None,
            None => {}
        }
        Ok(())
    }

    /// Nothing came of this one. `made`: its number.
    fn lose(&mut self, loss: Loss, made: u32, is_dropped: bool) {
        let mut lost = Lost {
            loss,
            is_dropped,
            since: made,
            told: None,
        };
        if let Some(before) = self.lost {
            lost.since = made.max(before.since);
            // The person did both before they knew, so the first one is what they have to do
            // again.
            let is_part_of_it = before.told.is_none_or(|told| made <= told)
                && !matches!(before.loss, Loss::Hole | Loss::Space)
                && loss != Loss::Click
                && !self.is_made_up(&before);
            if is_part_of_it {
                lost = Lost {
                    since: lost.since,
                    ..before
                };
            }
        }
        self.lost = Some(lost);
    }

    /// The keys behind what was lost go with it, but not those behind the next click.
    fn drop_keys_after(&mut self, made: u32) {
        let Some(lost) = self.lost else { return };
        let is_made_up_by = |kind, made| lost.is_made_up_by(kind, made);
        let mut sent = self.sent.iter();
        let mut is_made_up = sent.any(|it| is_made_up_by(it.kind, it.made));
        self.row.retain(|it| {
            is_made_up |= is_made_up_by(it.kind, it.made);
            is_made_up || it.made <= made || !it.kind.is_key()
        });
    }

    pub fn hand_there(&mut self, is_there: bool) {
        self.is_hand_there = is_there;
        let first = self.row.iter().find(|it| it.kind.is_key());
        if is_there && let Some(first) = first {
            self.lose(Loss::Part, first.made - 1, false);
            self.drop_keys_after(0);
        }
    }

    /// How it goes, if the person has to hear something new. There can be more to say.
    pub fn news(&mut self, now: Duration) -> Option<Hands> {
        let (was_slow, is_slow) = (self.told == Hands::Slow, self.is_slow(now));
        // The next click is on its way already, so there is nothing that they have to do.
        let is_made_up = self.lost.is_some_and(|lost| self.is_made_up(&lost));
        let state = match &mut self.lost {
            _ if self.is_hand_there => Hands::HandThere,
            _ if is_slow => Hands::Slow,
            None => Hands::Fine,
            Some(_) if is_made_up && !matches!(self.told, Hands::Slow | Hands::HandThere) => {
                return None;
            }
            Some(_) if is_made_up => Hands::Fine,
            Some(lost) => {
                let missed = match lost.loss {
                    Loss::Click => Hands::MissedClick,
                    Loss::Key | Loss::Space => Hands::MissedKey,
                    Loss::Part | Loss::Hole => Hands::MissedPart,
                };
                if self.told == missed && lost.told.is_some() {
                    return None;
                }
                // What comes before it says why, see `Hands::MissedClick`.
                match (lost.is_dropped, was_slow) {
                    (true, false) => Hands::Slow,
                    (false, true) => Hands::Fine,
                    _ => {
                        lost.told.get_or_insert(self.made);
                        self.told = missed;
                        return Some(missed);
                    }
                }
            }
        };
        let is_new = self.told != state;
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

/// Whether it puts a letter into a text, on every keyboard that EvolOS knows.
fn writes(key: Key) -> bool {
    // The letters and digits, the signs beside them, and the keypad.
    matches!(key.usage, keys::A..=keys::DIGIT_0 | 0x2D..=0x38 | 0x54..=0x64)
}

fn is_shortcut(key: Key) -> bool {
    // Together, they are the right Alt key, which writes.
    key.control != key.alt && !key.alt_graph
}

#[cfg(test)]
mod tests;
