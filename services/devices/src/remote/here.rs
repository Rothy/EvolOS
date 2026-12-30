//! This computer: what its managers may do here, and what they want now.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{
    Choice, DevicesEvent, PcOrder, PcState, RemoteAnswer, RemoteChoice, RemoteQuestion,
    RemoteRefusal, RemoteWish, UpdateRequest, What,
};
use evolos_unit::{Answer, Call, LEVEL, Part, Unit};

use super::Step;
use crate::{devices::Devices, stick::OnStick};

/// How long a question stays. The one that asks waits a little longer.
const CARD: Duration = Duration::from_secs(60);
/// Until the chat has said how this computer is. The one that asks waits for eight
/// seconds.
const TELLS: Duration = Duration::from_secs(5);
/// Until the chat has said that it shows the notice before a restart.
const SEEN: Duration = Duration::from_secs(5);
/// How long the chat shows it.
const NOTICE: u16 = 10;
/// If the computer still runs so long after the notice, the chat hangs now.
const LATE: Duration = Duration::from_secs(30);

/// What counts at this moment.
pub struct Rules<'a> {
    /// `None` until the stick has said what a person chose.
    choice: Option<RemoteChoice>,
    unit: Option<&'a Unit>,
    /// The active manager is just handing the unit over, or this computer is about to
    /// get it and waits for its stick.
    is_changing: bool,
}

impl<'a> Rules<'a> {
    pub fn new(on_stick: &OnStick, devices: &'a Devices, is_next: bool) -> Self {
        let choice = on_stick.choice().unwrap_or_default();
        Rules {
            choice: on_stick.knows_choice().then_some(choice),
            unit: devices.unit(),
            is_changing: devices.seat().is_paused() || is_next,
        }
    }

    /// The name of this member, which is empty for the one that started the unit.
    fn name(&self, key: PublicKey) -> Option<&'a str> {
        let mut all = self.unit?.members.all.iter();
        all.find(|one| one.key == key).map(|one| &*one.name)
    }

    /// What this member may do here with an order.
    fn operate(&self, from: PublicKey) -> Choice {
        let choice = self.choice.filter(|_| self.name(from).is_some());
        choice.unwrap_or_default().of(What::Operate)
    }
}

/// What is going on here because of a manager. There is one at a time.
struct Open {
    /// For the chat, never used twice.
    number: u32,
    /// The name of that manager in the unit.
    name: String,
    until: Duration,
    kind: Kind,
}

enum Kind {
    /// A person has to decide it for the call with this id.
    Question {
        id: u32,
        from: PublicKey,
        order: PcOrder,
    },
    /// Accepted. It happens, whatever the chat does.
    Restart { is_seen: bool },
}

#[derive(Default)]
pub struct Here {
    version: String,
    /// What the chat said last. `None` if it cannot be true any more.
    state: Option<PcState>,
    has_chat: bool,
    /// Until then, the chat has to say how this computer is. It stays here after
    /// that, so nobody waits again for a chat that hangs.
    tells_until: Option<Duration>,
    /// The calls that wait for it.
    looks: Vec<u32>,
    /// The last [`Open::number`].
    count: u32,
    open: Option<Open>,
    /// What the chat heard last about the choice.
    told: Option<DevicesEvent>,
    must_tell: bool,
}

impl Here {
    pub fn set_version(&mut self, version: String) {
        self.version = version;
    }

    pub fn set_state(&mut self, state: PcState) {
        self.state = Some(state);
        self.tells_until = None;
    }

    /// The chat needs to hear once more what a person chose.
    pub fn tell_choice(&mut self) {
        self.must_tell = true;
    }

    /// What a person chose, if the chat does not know it yet.
    pub fn choice_news(&mut self, on_stick: &OnStick, devices: &Devices) -> Option<DevicesEvent> {
        let is_known = devices.unit().is_some() && on_stick.knows_choice();
        let event = is_known.then(|| DevicesEvent::Remote {
            choice: on_stick.choice().unwrap_or_default(),
            was_asked: on_stick.choice().is_some(),
            can_save: on_stick.can_save_unit(),
        });
        let is_due = core::mem::take(&mut self.must_tell) || event != self.told;
        self.told.clone_from(&event);
        event.filter(|_| is_due)
    }

    pub fn chat_connected(&mut self, now: Duration) {
        self.chat_lost(now);
        self.has_chat = true;
    }

    /// A restart that only this chat knew about is open again.
    pub fn chat_lost(&mut self, now: Duration) {
        self.has_chat = false;
        self.state = None;
        self.tells_until = None;
        if let Some(open) = &mut self.open
            && let Kind::Restart { is_seen } = &mut open.kind
            && core::mem::take(is_seen)
        {
            open.until = now + SEEN;
        }
    }

    /// What is open, for the chat. Without one, nothing: the next chat gets it.
    pub fn show(&self, now: Duration) -> Option<Step> {
        let open = self.open.as_ref().filter(|_| self.has_chat)?;
        let number = open.number;
        let from = open.name.clone();
        Some(Step::Chat(match open.kind {
            Kind::Question { order, .. } => {
                let left = open.until.saturating_sub(now);
                DevicesEvent::RemoteQuestion(Some(RemoteQuestion {
                    number,
                    from,
                    wish: RemoteWish::Order(order),
                    seconds: Some(left.as_millis().div_ceil(1000) as u16),
                }))
            }
            Kind::Restart { .. } => DevicesEvent::Restart {
                number,
                from,
                seconds: NOTICE,
            },
        }))
    }

    fn open(&mut self, name: &str, until: Duration, kind: Kind) {
        self.count = self.count.wrapping_add(1);
        self.open = Some(Open {
            number: self.count,
            name: name.into(),
            until,
            kind,
        });
    }
}

/// What managers want.
impl Here {
    pub fn asked(
        &mut self,
        id: u32,
        from: PublicKey,
        call: Call,
        rules: &Rules,
        now: Duration,
    ) -> Vec<Step> {
        let order = match call {
            Call::Look => return self.look(id, rules, now),
            Call::Order(order) => order,
            // There is no session here yet.
            Call::Open { .. } => return refuse(id, RemoteRefusal::TooOld),
            Call::Why => return Vec::from([Step::Answer(id, Answer::Ended(None))]),
        };
        let mut steps = Vec::from([Step::Log(format!("remote: a manager wants {order:?}"))]);
        let cannot = match order {
            // Only the chat can hand it on.
            PcOrder::Install => {
                !self.has_chat || self.tells_until.is_some_and(|until| now >= until)
            }
            PcOrder::Restart => rules.is_changing,
        };
        let is_busy = self.open.is_some() || cannot;
        steps.extend(match rules.operate(from) {
            _ if rules.choice.is_none() => refuse(id, RemoteRefusal::NotNow),
            Choice::Never => refuse(id, RemoteRefusal::Never),
            _ if is_busy => refuse(id, RemoteRefusal::NotNow),
            Choice::Always => self.accept(id, from, order, rules, now),
            Choice::Ask => {
                let name = rules.name(from).unwrap_or_default();
                self.open(name, now + CARD, Kind::Question { id, from, order });
                let asks = Step::Answer(id, Answer::Asks);
                [asks].into_iter().chain(self.show(now)).collect()
            }
        });
        steps
    }

    /// It is answered in any case, so a manager sees what is allowed. But first the
    /// chat has to say how this computer is: one that hangs cannot take back what it
    /// has said before.
    fn look(&mut self, id: u32, rules: &Rules, now: Duration) -> Vec<Step> {
        self.looks.push(id);
        let mut steps = Vec::new();
        if self.has_chat {
            self.tells_until.get_or_insert(now + TELLS);
            steps.push(Step::Chat(DevicesEvent::AskState));
        }
        steps.extend(self.answer_looks(rules, now));
        steps
    }

    fn answer_looks(&mut self, rules: &Rules, now: Duration) -> Vec<Step> {
        if let Some(until) = self.tells_until {
            if now < until {
                return Vec::new();
            }
            self.state = None;
        }
        let looks = core::mem::take(&mut self.looks).into_iter();
        looks
            .map(|id| Step::Answer(id, self.says(rules, now)))
            .collect()
    }

    fn says(&self, rules: &Rules, now: Duration) -> Answer {
        let state = self.state.clone().map(|state| PcState {
            // All cells have the same clock.
            seconds: now.as_secs().try_into().unwrap_or(u32::MAX),
            ..state
        });
        Answer::Here {
            level: LEVEL,
            version: self.version.clone(),
            choice: rules.choice.unwrap_or_default(),
            state: state.map(|state| state.write()).unwrap_or_default(),
        }
    }

    fn accept(
        &mut self,
        id: u32,
        from: PublicKey,
        order: PcOrder,
        rules: &Rules,
        now: Duration,
    ) -> Vec<Step> {
        let mut steps = Vec::from([
            Step::Log(format!("remote: agreed to {order:?}")),
            Step::Answer(id, Answer::Done),
        ]);
        match order {
            PcOrder::Install => {
                let update = DevicesEvent::Update(UpdateRequest::Install);
                steps.push(Step::Chat(update));
            }
            PcOrder::Restart => {
                // Also without a chat, the answer needs a moment to arrive.
                let name = rules.name(from).unwrap_or_default();
                self.open(name, now + SEEN, Kind::Restart { is_seen: false });
                steps.extend(self.show(now));
            }
        }
        steps
    }

    /// Whoever asked does not wait any more.
    pub fn gone(&mut self, id: u32) -> Vec<Step> {
        self.looks.retain(|look| *look != id);
        let is_it =
            |open: &mut Open| matches!(open.kind, Kind::Question { id: of, .. } if of == id);
        let gone = self.open.take_if(is_it);
        gone.and_then(|_| self.question_is_over())
            .into_iter()
            .collect()
    }

    fn question_is_over(&self) -> Option<Step> {
        let over = Step::Chat(DevicesEvent::RemoteQuestion(None));
        self.has_chat.then_some(over)
    }

    /// Ends the question and says why.
    fn end_question(&mut self, id: u32, why: RemoteRefusal) -> Vec<Step> {
        self.open = None;
        let mut steps = refuse(id, why);
        steps.extend(self.question_is_over());
        steps
    }
}

/// What happens at this computer.
impl Here {
    /// What the chat says about the question or the notice with this number.
    pub fn answered(
        &mut self,
        number: u32,
        answer: RemoteAnswer,
        rules: &Rules,
        now: Duration,
    ) -> Vec<Step> {
        // The time may be over, or nobody may do it any more.
        let mut steps = self.go_on(rules, now);
        let Some(open) = self.open.as_mut().filter(|open| open.number == number) else {
            return steps;
        };
        match (&mut open.kind, answer) {
            (Kind::Restart { is_seen }, RemoteAnswer::Seen) => {
                if !core::mem::replace(is_seen, true) {
                    open.until = now + Duration::from_secs(NOTICE.into()) + LATE;
                }
            }
            (Kind::Question { id, .. }, RemoteAnswer::No) => {
                let id = *id;
                steps.extend(self.end_question(id, RemoteRefusal::No));
            }
            (&mut Kind::Question { id, from, order }, RemoteAnswer::Yes) => {
                self.open = None;
                steps.extend(self.question_is_over());
                steps.extend(self.accept(id, from, order, rules, now));
            }
            (Kind::Question { .. }, RemoteAnswer::Seen)
            | (Kind::Restart { .. }, RemoteAnswer::No | RemoteAnswer::Yes) => {}
        }
        steps
    }

    /// Does what is due.
    pub fn go_on(&mut self, rules: &Rules, now: Duration) -> Vec<Step> {
        let mut steps = self.answer_looks(rules, now);
        steps.extend(self.go_on_with_open(rules, now));
        steps
    }

    fn go_on_with_open(&mut self, rules: &Rules, now: Duration) -> Vec<Step> {
        let Some(open) = &self.open else {
            return Vec::new();
        };
        let is_over = now >= open.until;
        match open.kind {
            Kind::Question { id, from, .. }
                if rules.choice.is_some() && rules.operate(from) == Choice::Never =>
            {
                self.end_question(id, RemoteRefusal::Never)
            }
            Kind::Question { id, .. } if is_over => self.end_question(id, RemoteRefusal::NoAnswer),
            Kind::Restart { .. } if is_over => {
                self.open = None;
                let line = "the chat does not answer, so this computer restarts without it";
                Vec::from([Step::Log(format!("remote: {line}")), Step::Restart])
            }
            Kind::Question { .. } | Kind::Restart { .. } => Vec::new(),
        }
    }

    pub fn deadline(&self) -> Option<Duration> {
        let open = self.open.as_ref().map(|open| open.until);
        let is_asked = !self.looks.is_empty();
        let looks = is_asked.then(|| self.tells_until.unwrap_or_default());
        open.into_iter().chain(looks).min()
    }
}

fn refuse(id: u32, why: RemoteRefusal) -> Vec<Step> {
    let line = format!("remote: refused: {why:?}");
    Vec::from([Step::Log(line), Step::Answer(id, Answer::Refused(why))])
}
