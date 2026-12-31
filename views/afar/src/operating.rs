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
//! what it dropped itself, and what the person did before they had read of it.

use alloc::{collections::VecDeque, vec::Vec};
use core::{mem::replace, time::Duration};
use evolos_protocol::{Hand, Hands, Key, Missed, Scene, keys};
use evolos_remote_sdk::{Error, HELD, MOST_WAITING, SEEN, SEEN_CARD, SLOW};

/// A point of the other screen.
pub type Place = (u32, u32);

/// One that leaves: its number, the picture that the person saw, and what they did.
pub type Leaving = (u32, u32, Hand);

/// Nobody has read faster than this what they have to do again.
const READ: Duration = Duration::from_secs(1);
/// Whoever has written within this time still writes on without looking.
const WRITES_ON: Duration = Duration::from_secs(2);
/// Whoever does the same again this soon has not seen what came of the first one.
const TWICE: Duration = Duration::from_millis(500);
/// The mouse moves a little between the two clicks of a double click.
const NEAR: u32 = 8;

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
    /// It writes, or does no harm anywhere. A space between letters is one too.
    Letter,
    /// Counts everywhere like a letter, but the next ones can be for another place then.
    Order,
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
    /// `is_between`: it comes after something that writes.
    fn of(key: Key, is_between: bool) -> Kind {
        match key.usage {
            // If it does not write, the letters before it did not either. So nothing after it
            // has to wait, or each word would take as long as one way there and back.
            keys::SPACE if is_between => Kind::Letter,
            keys::SPACE => Kind::Space,
            _ if key.is_aimed() => Kind::Aimed,
            _ if stays(key) => Kind::Letter,
            _ => Kind::Order,
        }
    }

    fn is_letter(self) -> bool {
        matches!(self, Kind::Letter | Kind::Order)
    }

    /// It does something only where the last click or key led.
    fn is_key(self) -> bool {
        self.is_letter() || self == Kind::Space || self.leads()
    }

    /// A key after which the next ones can be for another place.
    fn leads(self) -> bool {
        matches!(self, Kind::Aimed | Kind::Order)
    }

    /// Where the next ones go is not clear before its answer.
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
    /// See [`is_twice`].
    is_again: bool,
}

/// Has left, and has no answer yet.
struct Sent {
    count: u32,
    kind: Kind,
    since: Duration,
    made: u32,
    /// The window there can say that this key did nothing.
    can_be_refused: bool,
    /// See [`is_twice`].
    is_again: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Loss {
    Click,
    Key,
    /// A space that should press something. Only after this, another one can make up for it.
    /// After all others it could just write, into the wrong field.
    Space,
    /// To do the last one again is not enough: more than one can be missing, or somebody
    /// there, or a card here, may have taken one.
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
    /// The same when it was said above the picture. See [`Operating::has_read`].
    told: Option<u32>,
}

impl Lost {
    /// Whether this one makes up for it, if something comes of it. A click says by itself
    /// where the person wants to go. A key does so only if they knew what was lost. One that
    /// they pressed before they could read it is not here, because it was lost as well.
    fn is_made_up_by(&self, kind: Kind, made: u32) -> bool {
        let is_told = self.told.is_some_and(|told| made > told);
        match kind {
            Kind::Press if self.loss != Loss::Hole => made > self.since,
            Kind::Press | Kind::Aimed => is_told,
            Kind::Space => is_told && matches!(self.loss, Loss::Space | Loss::Hole),
            Kind::Letter | Kind::Order => is_told && self.loss == Loss::Hole,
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
    /// When they pressed the last letter, wherever it went.
    wrote: Option<Duration>,
    /// The last click or key that did not get lost here, when it was, and whether it only
    /// was the one before it once more.
    last: Option<(Hand, Duration, bool)>,
    /// They have clicked or pressed a key, so they have a place in mind where they write.
    has_begun: bool,
    /// For the next answer.
    missed: Option<Missed>,
    is_hand_there: bool,
    /// Until it is made up for.
    lost: Option<Lost>,
    /// What stands above the picture.
    told: Hands,
    /// The person can read it since then: it is there, and they have pressed no key that was
    /// lost with it.
    said: Duration,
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
        if kind.is_key() || kind == Kind::Press {
            let is_again = self
                .last
                .is_some_and(|(last, since, _)| now < since + TWICE && is_twice(last, hand));
            self.last = Some((hand, now, is_again));
        }
        self.row.push_back(Waiting {
            kind,
            hand,
            picture,
            since: now,
            made: if is_of_press { self.press } else { self.made },
            can_wait: kind == Kind::Letter,
            is_again: self.last.is_some_and(|(_, _, is_again)| is_again),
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
        // Without the Tab, what comes next would be written into the field before it. It
        // presses nothing, and the other side still looks whether it means the same.
        let is_between = matches!(key.usage, keys::SPACE | keys::TAB)
            && self.writes
            && self.lost.is_none_or(|lost| self.is_made_up(&lost));
        let kind = Kind::of(key, is_between);
        let can_wait = kind.is_letter() || is_between;
        let writes = match key.usage {
            keys::SPACE => is_between,
            _ if key.is_aimed() || is_shortcut(key) => false,
            _ => self.writes || writes(key),
        };
        let has_read = self.has_read(now);
        if kind.is_letter() {
            self.wrote = Some(now);
        }
        self.has_begun = true;
        // Nothing of what is lost here leads anywhere.
        self.writes = false;
        if self.is_hand_there {
            // The person reads that it waits. Meanwhile, somebody there can click elsewhere.
            return self.lose(Loss::Part, self.made, false);
        }
        if self.is_lost_too(kind, has_read) {
            // Whoever presses one key after another does not look above the picture either.
            self.said = now;
            if kind.leads() {
                self.lose_more(self.made);
            }
            return;
        }
        let is_slow = self.is_slow(now);
        if !is_slow {
            self.push_place(now);
        }
        let waiting = self.row.iter().filter(|it| it.can_wait).count();
        let has_room = if can_wait {
            waiting < MOST_WAITING
        } else {
            !(is_slow || self.has_hole())
        };
        if has_room {
            self.push(kind, Hand::Key(key), now);
            if let Some(last) = self.row.back_mut() {
                last.can_wait = can_wait;
            }
            self.writes = writes;
            return;
        }
        self.made += 1;
        match kind {
            Kind::Letter => self.lose(Loss::Hole, self.made, true),
            Kind::Space => self.lose(Loss::Space, self.made, true),
            // To press it again would not help, because it makes up for nothing.
            Kind::Order => self.lose(Loss::Part, self.made, false),
            _ => self.lose(Loss::Key, self.made, true),
        }
    }

    /// Whether the person can know by now what stands above the picture. Whoever writes on
    /// does not look there, and their next Tab is for the field after one that they never
    /// reached.
    fn has_read(&self, now: Duration) -> bool {
        let is_said = matches!(
            self.told,
            Hands::MissedClick | Hands::MissedKey | Hands::MissedPart
        );
        let writes_on = self.wrote.is_some_and(|wrote| now < wrote + WRITES_ON);
        is_said && now >= self.said + READ && !writes_on
    }

    /// Whether this key goes with what was lost before it.
    fn is_lost_too(&self, kind: Kind, has_read: bool) -> bool {
        let Some(lost) = self.lost.filter(|lost| !self.is_made_up(lost)) else {
            return false;
        };
        let is_told = lost.told.is_some();
        match (lost.loss, kind) {
            (Loss::Hole, Kind::Aimed) => false,
            (Loss::Hole, _) => !is_told,
            (Loss::Space, Kind::Space) | (_, Kind::Aimed) => !(is_told && has_read),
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
                self.has_begun |= is_on_picture;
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
    fn is_open(&self, kind: Kind) -> bool {
        // Two spaces are for the same place, whatever comes of the first one.
        let is_same = |it: &Sent| it.kind == Kind::Space && kind == Kind::Space;
        let mut sent = self.sent.iter();
        self.is_pressed_there || sent.any(|it| it.kind.is_open() && !is_same(it))
    }

    /// Clicks and aimed keys never leave late. But a key is not late if it only waits for
    /// the letters before it, and these for an answer that comes in time. A press takes
    /// everything up to its end with it. `asked`: when the connection took something before.
    fn drop_late(&mut self, asked: Duration, now: Duration) {
        let waits = self.waits(now);
        let is_held = self.is_pressed_there;
        let mut is_dropped = false;
        let mut lost = Vec::new();
        self.row.retain(|it| {
            let is_key = matches!(it.kind, Kind::Space | Kind::Aimed);
            let since = if is_key && !is_held {
                it.since.max(asked)
            } else {
                it.since
            };
            let is_late = waits || now >= since + SLOW;
            let is_of_press = is_dropped && matches!(it.kind, Kind::Held | Kind::End);
            match it.kind {
                Kind::Letter | Kind::Order => true,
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
        let asked = replace(&mut self.asked, now);
        self.drop_late(asked, now);
        let next = self.next_in_row(now).and_then(|at| self.row.remove(at));
        let next = next.or_else(|| self.next_place(now))?;
        Some(self.leaves(next, now))
    }

    fn next_in_row(&self, now: Duration) -> Option<usize> {
        let front = self.row.front()?.kind;
        // A click chooses something only at its end, so no key overtakes that.
        let has_to_wait = match front {
            Kind::Letter | Kind::Order | Kind::Space => self.waits(now) || self.is_open(front),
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
            is_again: false,
        })
    }

    fn leaves(&mut self, next: Waiting, now: Duration) -> Leaving {
        self.count += 1;
        self.sent.push_back(Sent {
            count: self.count,
            kind: next.kind,
            since: now,
            made: next.made,
            can_be_refused: matches!(next.hand, Hand::Key(key) if key.is_aimed()),
            is_again: next.is_again,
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
        // Whether all of it only was there twice.
        let mut is_again = true;
        let (mut presses, mut refusable, mut has_aimed, mut has_space) = (0, 0, false, false);
        while let Some(sent) = self.sent.pop_front_if(|sent| sent.count <= count) {
            let lost = self.lost.as_ref();
            is_made_up |= lost.is_some_and(|lost| lost.is_made_up_by(sent.kind, sent.made));
            // They overtake letters.
            if matches!(sent.kind, Kind::Place | Kind::Wheel) {
                continue;
            }
            last = last.max(sent.made);
            presses += u32::from(sent.kind == Kind::Press);
            refusable += u32::from(sent.can_be_refused);
            is_again &= sent.is_again;
            has_aimed |= sent.kind == Kind::Aimed;
            has_space |= sent.kind == Kind::Space;
        }

        // One answer can be for several of them, with the first reason. Then nobody knows
        // which key it was, or what came of a click after it.
        let is_clear = presses + refusable == 1;
        // The first one did, and led where the person wanted to go. An end alone says nothing
        // about that: its press may have made up for the first one just now.
        let has_worked = is_again && presses + refusable > 0 && self.lost.is_none();
        let loss = match self.missed.take() {
            None => None,
            Some(Missed::Click | Missed::Key) if has_worked => None,
            Some(Missed::Click) => Some(Loss::Click),
            Some(Missed::Key) if is_clear && has_aimed => Some(Loss::Key),
            Some(Missed::Key) if is_clear && has_space => Some(Loss::Space),
            Some(Missed::Key) => Some(Loss::Part),
            Some(Missed::HandThere) => (last > 0).then_some(Loss::Part),
        };
        match loss {
            Some(loss) => {
                self.lose(loss, last, false);
                // All keys before it have left before it.
                self.drop_keys_after(0);
                // It can still work. Then a space would write where it led.
                let leads = self.sent.iter().rfind(|it| it.kind.leads());
                if loss == Loss::Space
                    && let Some(made) = leads.map(|it| it.made)
                {
                    self.lose_more(made);
                }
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
            // The person did both before they knew.
            let is_both = before.told.is_none_or(|told| made <= told) && !self.is_made_up(&before);
            match (before.loss, loss) {
                _ if !is_both => {}
                (_, Loss::Click) | (Loss::Hole, _) | (Loss::Space, Loss::Space) => {}
                // It is what they have to do again.
                (Loss::Click | Loss::Part, _) => {
                    lost = Lost {
                        since: lost.since,
                        ..before
                    }
                }
                (Loss::Key | Loss::Space, _) => {
                    self.lost = Some(before);
                    return self.lose_more(made);
                }
            }
        }
        self.lost = Some(lost);
    }

    /// Another key that leads somewhere is lost as well, so it is not enough any more to do
    /// one of them again. `made`: its number.
    fn lose_more(&mut self, made: u32) {
        if let Some(lost) = &mut self.lost
            && matches!(lost.loss, Loss::Key | Loss::Space | Loss::Hole)
        {
            *lost = Lost {
                loss: Loss::Part,
                // Right after `Hands::Slow`, it would say that only letters are missing.
                is_dropped: false,
                since: made.max(lost.since),
                told: None,
            };
        }
    }

    /// The keys behind what was lost go with it, but not those behind the next click.
    fn drop_keys_after(&mut self, made: u32) {
        let Some(lost) = self.lost else { return };
        let is_made_up_by = |kind, made| lost.is_made_up_by(kind, made);
        let mut sent = self.sent.iter();
        let mut is_made_up = sent.any(|it| is_made_up_by(it.kind, it.made));
        let mut leads = None;
        self.row.retain(|it| {
            is_made_up |= is_made_up_by(it.kind, it.made);
            let stays = is_made_up || it.made <= made || !it.kind.is_key();
            if !stays && it.kind.leads() {
                leads = Some(it.made);
            }
            stays
        });
        if let Some(made) = leads {
            self.lose_more(made);
        }
    }

    /// Whoever is there can choose another field, so what the person writes needs a click
    /// afterwards, also if nothing of it was lost.
    pub fn hand_there(&mut self, is_there: bool) {
        self.is_hand_there = is_there;
        if !is_there || !self.has_begun {
            return;
        }
        // What still waits here comes there after that hand.
        let mut row = self.row.iter();
        let first = row.find(|it| it.kind.is_key() || it.kind == Kind::Press);
        let last = first.map_or(self.made, |first| first.made - 1);
        self.lose(Loss::Part, last, false);
        self.drop_keys_after(0);
    }

    /// A card of this computer was above the view, and is gone. It may have taken a Tab, so
    /// this is the same as after a hand there. The person sees only now what stands there.
    pub fn uncovered(&mut self, now: Duration) {
        if self.has_begun {
            self.lose(Loss::Part, self.made, false);
            self.said = now;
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
                        self.said = now;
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

/// Whether it only is the same once more, as in a double click. If it is refused, what the
/// first one did is there already, so nothing is missing. But two Tabs or arrows lead further
/// than one.
fn is_twice(first: Hand, second: Hand) -> bool {
    match (first, second) {
        (Hand::Pointer { x, y, .. }, Hand::Pointer { x: x2, y: y2, .. }) => {
            x.abs_diff(x2) <= NEAR && y.abs_diff(y2) <= NEAR
        }
        (Hand::Key(first), Hand::Key(second)) => {
            let answers = [keys::ENTER, keys::KEYPAD_ENTER, keys::SPACE, keys::ESCAPE];
            first == second && answers.contains(&first.usage)
        }
        _ => false,
    }
}

/// Whether it puts a letter into a text, on every keyboard that EvolOS knows.
fn writes(key: Key) -> bool {
    // The letters and digits, the signs beside them, and the keypad.
    matches!(key.usage, keys::A..=keys::DIGIT_0 | 0x2D..=0x38 | 0x54..=0x64)
}

/// Whether it only changes the text where it is. All others, such as Control + K, can open
/// something or choose another field.
fn stays(key: Key) -> bool {
    let edits = matches!(
        key.usage,
        keys::BACKSPACE | keys::DELETE | keys::HOME | keys::END
    );
    (writes(key) || edits) && !key.control && !key.alt
}

fn is_shortcut(key: Key) -> bool {
    // Together, they are the right Alt key, which writes.
    key.control != key.alt && !key.alt_graph
}

#[cfg(test)]
mod tests;
