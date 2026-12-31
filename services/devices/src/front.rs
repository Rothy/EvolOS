//! The side of a manager that does not keep the list: what its chat sees, and what becomes
//! of what a person wants there. The other side is [`crate::desk::Desk`], and
//! docs/adr/0051-units.md says why.

use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::{mem::take, net::SocketAddr, time::Duration};
use evolos_device::{Function, PublicKey};
use evolos_protocol::{
    DeskState, DeviceProblem, DevicesEvent, DevicesRequest, FROM_ANOTHER_PC, PairingProblem,
};

use crate::desk::{Carry, FORM, FromDesk, ON_WAY, ToDesk, carry, id_of_answer, refused};

use known::{Known, is_possible};
use wishes::Wishes;

mod known;
#[cfg(test)]
mod random_tests;
mod wishes;

/// So long, the page stays as it is without a word from the other manager. A planned change
/// takes about half of it.
const PATIENCE: Duration = Duration::from_secs(10);
/// After this time, the other manager hears again that a device was paired here.
const AGAIN: Duration = Duration::from_secs(5);
/// Then a person hears that it is in no list.
const LAST: Duration = Duration::from_secs(120);

/// What the chat of this computer hears about the devices, and from whom.
#[derive(Default)]
pub struct Front {
    state: DeskState,
    /// As [`Front::go_on`] heard it last.
    there: Option<There>,
    /// Since when it is like that.
    since: Duration,
    /// The last line on which the other side said that it has a desk.
    here: Option<Here>,
    has_chat: bool,
    /// Counts up, so that nothing old is mistaken for something new.
    stream: u32,
    /// The other side was asked for everything, and nothing has ended that.
    is_streaming: bool,
    /// Everything of this stream has arrived.
    is_complete: bool,
    /// The chat hears the other one, or saw it last.
    is_copy_silent: bool,
    /// The chat gets the own copy, and then hears what is not in it.
    is_copy_coming: bool,
    events: VecDeque<Waiting>,
    wishes: Wishes,
    known: Known,
    /// Devices at the cable that the other one has to know of.
    at_cable: Vec<PublicKey>,
    paired: Vec<Waits>,
    /// How many of them had no number of a chat.
    numbers: u32,
}

struct Here {
    from: PublicKey,
    line: u32,
    form: Form,
    /// How many events came on this line. The other side counts in the same way.
    arrived: u32,
    /// So many of them are done with, and the other side does not know it yet.
    done: u8,
}

/// Of the messages of the other side.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Same,
    Older,
    Newer,
}

/// Something for the chat.
struct Waiting {
    /// The number of the event on the line that is there now. `None` for what was made here
    /// or came on another one.
    number: Option<u32>,
    /// `None` stands for [`FromDesk::Complete`].
    event: Option<DevicesEvent>,
}

/// A paired device without an answer.
struct Waits {
    new: PairedHere,
    /// The one for [`ToDesk::Paired`].
    id: u32,
    since: Duration,
    /// In which stream and when the other one heard of it last.
    said: Option<(u32, Duration)>,
}

/// What has to happen now, in this order.
#[derive(Debug, Default)]
pub struct Turn {
    /// To the manager in [`There`].
    pub messages: Vec<ToDesk>,
    /// For the chat, before anything that [`Front::next`] gives.
    pub chat: Vec<DevicesEvent>,
    /// After `chat`, the chat gets everything from the own copy.
    pub shows_copy: bool,
    /// This computer keeps the list by now, so it adds these itself.
    pub add_here: Vec<PairedHere>,
    /// For the log. It names nobody.
    pub note: Option<&'static str>,
}

/// The content of [`ToDesk::Paired`] without `stream`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedHere {
    /// `None`: the chat that asked is gone. A new one counts its numbers from the beginning,
    /// so it must not hear this one. For [`ToDesk::Paired`], the front then takes a number
    /// from [`evolos_protocol::FROM_ANOTHER_PC`] on, which no chat can have.
    pub id: Option<u32>,
    pub device: PublicKey,
    pub name: String,
    pub is_typed: bool,
    pub at: Vec<SocketAddr>,
    pub functions: Vec<Function>,
}

/// The manager that keeps the list, if it is another one, and the line to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct There {
    pub key: PublicKey,
    pub line: Option<u32>,
}

/// Whether this says how the list or a device is, so that two computers could contradict each
/// other. Everything else is only known here: the unit, a question of Automation, and the
/// answer to what was done or refused here. Somebody waits for these.
pub(crate) fn is_of_copy(event: &DevicesEvent) -> bool {
    matches!(carry(event), Carry::State | Carry::Page)
}

impl Here {
    fn done(&mut self) {
        self.done = self.done.saturating_add(1);
    }
}

impl Waits {
    /// A repetition must not take back a newer name.
    fn new_one(&self) -> PairedHere {
        PairedHere {
            is_typed: self.new.is_typed && self.said.is_none(),
            ..self.new.clone()
        }
    }

    fn is_due(&self, stream: u32, now: Duration) -> bool {
        self.said
            .is_none_or(|(last, at)| last != stream || now >= at + AGAIN)
    }
}

impl Front {
    pub fn state(&self) -> DeskState {
        self.state
    }

    /// Only [`crate::desk::Way::Desk`]. What cannot leave now is answered at once.
    pub fn ask(&mut self, request: DevicesRequest) -> Vec<DevicesEvent> {
        let seen = self.seen();
        let answer = match request {
            // The view says it after the first event of a stream, and not again.
            DevicesRequest::Watch(device) => {
                if self.is_streaming {
                    self.wishes.watch(device, seen);
                }
                None
            }
            request if self.state != DeskState::Open => {
                refused(&request, DeviceProblem::NotReached)
            }
            request => self.wishes.add(request, seen),
        };
        answer.into_iter().collect()
    }

    /// How many events of this line the chat has taken.
    fn seen(&self) -> u32 {
        let next = self.events.iter().find_map(|waiting| waiting.number);
        let arrived = self.here.as_ref().map_or(0, |here| here.arrived);
        next.map_or(arrived, |next| next.wrapping_sub(1))
    }

    /// A person paired a device at the cable here. The answer comes with [`Front::next`].
    pub fn paired(&mut self, mut paired: PairedHere, now: Duration) {
        paired.at.truncate(2);
        let id = paired.id.unwrap_or_else(|| self.own_number());
        self.paired.push(Waits {
            new: paired,
            id,
            since: now,
            said: None,
        });
    }

    /// One that no chat can have.
    fn own_number(&mut self) -> u32 {
        self.numbers = self.numbers.wrapping_add(1);
        FROM_ANOTHER_PC | (self.numbers & (FROM_ANOTHER_PC - 1))
    }

    /// Without a stream, this is lost. Then a move that runs can take the device along.
    pub fn at_cable(&mut self, device: PublicKey) {
        if self.is_streaming {
            self.at_cable.push(device);
        }
    }

    /// Whether the chat hears this event of the computer here. While the other one speaks,
    /// only the own copy is silent, see [`is_of_copy`].
    pub fn lets_through(&self, event: &DevicesEvent) -> bool {
        !is_of_copy(event) || self.is_copy_shown()
    }

    /// Not while the other one speaks, and not in the seconds after that. Each new version
    /// of the copy would say that no device is connected.
    fn is_copy_shown(&self) -> bool {
        !self.is_copy_silent
    }

    /// The chat got this, so the front knows what it has to take back later.
    pub fn told(&mut self, event: &DevicesEvent) {
        self.known.told(event);
    }

    /// `from`: who said it, and `line`: on which line. `Center` gives every message for the
    /// desk without looking at the role again: it was right when the message was read, and
    /// `Took` and a change of the role can arrive in one piece. The front knows whom it
    /// asked. A line can be new here, because [`FromDesk::Here`] can come before the first
    /// [`Front::go_on`] with it.
    pub fn receive(&mut self, message: FromDesk, from: PublicKey, line: u32, now: Duration) {
        let is_known = |here: &&mut Here| (here.from, here.line) == (from, line);
        let here = self.here.as_mut().filter(is_known);
        if let FromDesk::Here { form } = message {
            if here.is_none() {
                self.meet(form, from, line);
            }
            return;
        }
        let Some(here) = here.filter(|here| here.form == Form::Same) else {
            return;
        };
        let is_now = |stream| self.is_streaming && stream == self.stream;
        match message {
            FromDesk::Here { .. } => {}
            FromDesk::Event {
                stream,
                sent,
                event,
            } => {
                here.arrived = here.arrived.wrapping_add(1);
                let number = here.arrived;
                let on_way = self.events.iter().filter(|one| one.number.is_some());
                // More than that were never allowed.
                let has_room = on_way.count() < ON_WAY.into();
                if !is_now(stream) || !has_room || !self.push(*event, number, sent, now) {
                    self.count();
                }
            }
            FromDesk::Took {
                stream,
                number,
                result,
            } if is_now(stream) => {
                let event = self.wishes.took(number, result, here.arrived);
                self.events.extend(event.map(own));
            }
            FromDesk::Complete { stream } if is_now(stream) && !self.is_complete => {
                self.is_complete = true;
                self.events.push_back(Waiting {
                    number: None,
                    event: None,
                });
            }
            FromDesk::Took { .. } | FromDesk::Complete { .. } => {}
        }
    }

    fn meet(&mut self, form: u16, from: PublicKey, line: u32) {
        let form = match form {
            FORM => Form::Same,
            ..FORM => Form::Older,
            _ => Form::Newer,
        };
        self.here = Some(Here {
            from,
            line,
            form,
            arrived: 0,
            done: 0,
        });
        // They belong to a line that is gone.
        self.events.iter_mut().for_each(|one| one.number = None);
    }

    /// Whether the chat gets it.
    fn push(
        &mut self,
        mut event: DevicesEvent,
        number: u32,
        sent: Duration,
        now: Duration,
    ) -> bool {
        match carry(&event) {
            Carry::Local => return false,
            Carry::Answer if !self.close(&mut event) => return false,
            _ if !is_possible(&event) => {
                self.wishes.saw(number, &mut event);
                return false;
            }
            _ => {}
        }
        if let DevicesEvent::Device(info) = &mut event {
            // The clocks of two PCs have nothing in common. Before this one started, it has
            // no time for that, and `None` would mean never.
            let ago = |at| now.saturating_sub(sent.saturating_sub(at));
            info.last_contact = info.last_contact.map(ago);
        }
        self.events.push_back(Waiting {
            number: Some(number),
            event: Some(event),
        });
        true
    }

    /// Whether the chat waits for this answer. From now on it is answered, also if the line
    /// ends before the chat takes it.
    fn close(&mut self, answer: &mut DevicesEvent) -> bool {
        let device = match *answer {
            DevicesEvent::Paired { device, .. } => Some(device),
            DevicesEvent::NotPaired { .. } => None,
            _ => return id_of_answer(answer).is_some_and(|id| self.wishes.answered(*id)),
        };
        let id = id_of_answer(answer).copied();
        let mut paired = self.paired.iter();
        let is_it = |one: &Waits| {
            Some(one.id) == id && device.is_none_or(|device| device == one.new.device)
        };
        let at = paired.position(is_it);
        // Without a number, the chat that asked is gone.
        at.is_some_and(|at| self.paired.remove(at).new.id.is_some())
    }

    /// One more event of this line is done with.
    fn count(&mut self) {
        self.here.iter_mut().for_each(Here::done);
    }

    /// A message with the same form that cannot be read.
    pub fn unreadable(&mut self, from: PublicKey, line: u32) {
        if let Some(here) = &mut self.here
            && (here.from, here.line, here.form) == (from, line, Form::Same)
        {
            here.form = Form::Newer;
        }
    }

    /// Everything of the own copy follows at once, and [`Front::lets_through`] has to let it
    /// pass until the next [`Front::go_on`].
    pub fn chat_connected(&mut self) {
        self.forget();
        self.has_chat = true;
    }

    pub fn chat_lost(&mut self) {
        self.forget();
        self.has_chat = false;
    }

    /// A new chat counts its numbers from the beginning and knows nothing, so nothing that
    /// the last one wanted may leave or arrive.
    fn forget(&mut self) {
        while self.take().is_some() {}
        self.wishes.forget();
        self.known = Known::default();
        self.at_cable.clear();
        for at in 0..self.paired.len() {
            if self.paired[at].new.id.take().is_some() {
                self.paired[at].id = self.own_number();
            }
        }
        (self.is_streaming, self.is_copy_silent, self.is_copy_coming) = (false, false, false);
        if self.state == DeskState::Open {
            self.state = DeskState::Asking;
        }
    }

    /// `there`: `None` if this computer keeps the list or has no unit. For
    /// [`Turn::add_here`], `Center::add` looks which of both it is. `Center` calls this
    /// after all messages of a step.
    pub fn go_on(&mut self, there: Option<There>, now: Duration) -> Turn {
        let mut turn = Turn::default();
        if take(&mut self.is_copy_coming) {
            turn.chat = self.known.gone();
            turn.chat.iter().for_each(|gone| self.known.told(gone));
        }
        let is_other = there != self.there;
        if is_other {
            (self.there, self.since) = (there, now);
        }
        let mut answers = Vec::new();
        if self.is_streaming && (is_other || self.form() != Some(Form::Same)) {
            answers = self.end();
            turn.note = Some("the visit at the other manager ended");
        }
        self.change(self.state_at(now), &mut answers, &mut turn);
        turn.chat.append(&mut answers);
        if there.is_none() {
            let paired = take(&mut self.paired);
            turn.add_here = paired.iter().map(Waits::new_one).collect();
        }
        self.give_up(now, &mut turn);
        if self.form() == Some(Form::Same) {
            self.speak(now, &mut turn);
        }
        if !self.has_chat {
            turn.chat.clear();
            turn.shows_copy = false;
        }
        turn
    }

    /// `None` as long as the other side has not said it on the line that is there now.
    fn form(&self) -> Option<Form> {
        let there = self.there?;
        let here = self.here.as_ref()?;
        (there.key == here.from && there.line == Some(here.line)).then_some(here.form)
    }

    /// Nothing of this stream counts any more. Returns what becomes of the requests.
    fn end(&mut self) -> Vec<DevicesEvent> {
        self.is_streaming = false;
        self.at_cable.clear();
        self.keep_answers();
        self.wishes.end()
    }

    /// Drops what the next stream or the copy says again.
    fn keep_answers(&mut self) {
        for _ in 0..self.events.len() {
            if let Some((_, Some(event))) = self.take()
                && !is_of_copy(&event)
            {
                self.events.push_back(own(event));
            }
        }
    }

    fn state_at(&self, now: Duration) -> DeskState {
        let Some(there) = self.there else {
            return DeskState::Here;
        };
        let is_late = now >= self.since + PATIENCE;
        match self.form() {
            Some(Form::Same) if self.is_streaming && self.state == DeskState::Open => {
                DeskState::Open
            }
            Some(Form::Same) => DeskState::Asking,
            Some(Form::Older) => DeskState::Older,
            Some(Form::Newer) => DeskState::Newer,
            None if there.line.is_some() && is_late => DeskState::Older,
            None if there.line.is_none() && (is_late || self.state == DeskState::Away) => {
                DeskState::Away
            }
            None => DeskState::Asking,
        }
    }

    fn change(&mut self, state: DeskState, answers: &mut Vec<DevicesEvent>, turn: &mut Turn) {
        if state == self.state {
            return;
        }
        self.state = state;
        if state != DeskState::Asking {
            // Only answers wait here now. They are older than what follows.
            while let Some((_, event)) = self.take() {
                turn.chat.extend(event);
            }
            turn.chat.append(answers);
            turn.shows_copy = true;
            self.known.begin();
            (self.is_copy_silent, self.is_copy_coming) = (false, self.has_chat);
        }
        turn.chat.push(DevicesEvent::Desk(state));
        if self.form().is_some_and(|form| form != Form::Same) {
            turn.note = Some("the other manager has another version of the desk");
        }
    }

    /// Nobody has said anything about these devices for too long.
    fn give_up(&mut self, now: Duration, turn: &mut Turn) {
        let is_late = |one: &mut Waits| now >= one.since + LAST;
        let late = self.paired.extract_if(.., is_late);
        let ids = late.filter_map(|one| one.new.id);
        turn.chat.extend(ids.map(|id| DevicesEvent::NotPaired {
            id,
            problem: PairingProblem::Away,
        }));
    }

    /// The other side understands what this one says.
    fn speak(&mut self, now: Duration, turn: &mut Turn) {
        if self.has_chat && !self.is_streaming {
            self.stream = self.stream.wrapping_add(1);
            (self.is_streaming, self.is_complete) = (true, false);
            self.is_copy_silent = true;
            self.known.begin();
            let stream = self.stream;
            turn.messages.push(ToDesk::Open { stream });
            turn.note = Some("asks the other manager for its devices");
        }
        let done = self.here.as_mut().map(|here| take(&mut here.done));
        let done = done.filter(|count| *count > 0);
        turn.messages
            .extend(done.map(|count| ToDesk::Heard { count }));
        if !self.is_streaming {
            return;
        }
        let stream = self.stream;
        let at_cable = self.at_cable.drain(..);
        let at_cable = at_cable.map(|device| ToDesk::AtCable { stream, device });
        turn.messages.extend(at_cable);
        for one in &mut self.paired {
            if one.is_due(stream, now) {
                let new = one.new_one();
                one.said = Some((stream, now));
                turn.messages.push(ToDesk::Paired {
                    stream,
                    id: one.id,
                    device: new.device,
                    name: new.name,
                    is_typed: new.is_typed,
                    at: new.at,
                    functions: new.functions,
                });
            }
        }
        if self.state == DeskState::Open {
            let asks = core::iter::from_fn(|| self.wishes.leave(stream));
            turn.messages.extend(asks);
        }
    }

    /// Takes the next one from the queue, with its number.
    fn take(&mut self) -> Option<(Option<u32>, Option<DevicesEvent>)> {
        let Waiting { number, event } = self.events.pop_front()?;
        if number.is_some() {
            self.count();
        }
        Some((number, event))
    }

    /// The next event, asked for only while the own queue of the chat is empty.
    pub fn next(&mut self) -> Option<DevicesEvent> {
        loop {
            let (number, event) = self.take()?;
            let Some(mut event) = event else {
                let gone = self.known.gone();
                if gone.is_empty() {
                    self.state = DeskState::Open;
                    return Some(DevicesEvent::Desk(self.state));
                }
                // It comes once more behind them.
                self.events.push_front(Waiting {
                    number: None,
                    event: None,
                });
                gone.into_iter()
                    .rev()
                    .for_each(|gone| self.events.push_front(own(gone)));
                continue;
            };
            if let Some(number) = number {
                self.wishes.saw(number, &mut event);
            }
            if self.known.has_room(&event) {
                self.known.told(&event);
                return Some(event);
            }
        }
    }

    /// How much waits here for the chat or for the other manager.
    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.events.len() + self.wishes.kept() + self.at_cable.len() + self.paired.len()
    }

    /// When [`Front::go_on`] has something to do at the latest. After a [`Front::next`],
    /// that can be at once.
    pub fn deadline(&self) -> Option<Duration> {
        let form = self.form();
        let is_same = form == Some(Form::Same);
        let here = self.here.as_ref().filter(|_| is_same);
        let is_open = self.state == DeskState::Open;
        let is_due = self.is_copy_coming
            || here.is_some_and(|here| here.done > 0)
            || (is_same && self.has_chat && !self.is_streaming)
            || !self.at_cable.is_empty()
            || (is_open && self.wishes.can_leave());
        let is_silent = self.there.is_some() && form.is_none();
        let is_waiting = is_silent && self.state == DeskState::Asking;
        let state = is_waiting.then(|| self.since + PATIENCE);
        let paired = self.paired.iter().map(|one| {
            let last = one.since + LAST;
            match one.said {
                _ if !self.is_streaming => last,
                Some((stream, at)) if stream == self.stream => last.min(at + AGAIN),
                _ => Duration::ZERO,
            }
        });
        let is_due = is_due.then_some(Duration::ZERO);
        paired.chain(state).chain(is_due).min()
    }
}

/// Made here, for the chat here.
fn own(event: DevicesEvent) -> Waiting {
    Waiting {
        number: None,
        event: Some(event),
    }
}
