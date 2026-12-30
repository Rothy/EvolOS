//! This computer: what its managers may do here, and what they want now.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{
    Choice, DevicesEvent, PcOrder, PcState, RemoteAnswer, RemoteChoice, RemoteQuestion,
    RemoteRefusal, RemoteWish, UpdateRequest, What,
};
use evolos_secure::Random;
use evolos_unit::{Answer, Call, LEVEL, Part, Unit};

use super::{
    Step,
    session::{Shown, Wanted, refusal_word, short_layout},
};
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
    /// Another computer that somebody here sees or wants to see.
    looks_at: Option<PublicKey>,
}

impl<'a> Rules<'a> {
    pub fn new(
        on_stick: &OnStick,
        devices: &'a Devices,
        is_next: bool,
        looks_at: Option<PublicKey>,
    ) -> Self {
        let choice = on_stick.choice().unwrap_or_default();
        Rules {
            choice: on_stick.knows_choice().then_some(choice),
            unit: devices.unit(),
            is_changing: devices.seat().is_paused() || is_next,
            looks_at,
        }
    }

    /// The name of this member, which is empty for the one that started the unit.
    fn name(&self, key: PublicKey) -> Option<&'a str> {
        let mut all = self.unit?.members.all.iter();
        all.find(|one| one.key == key).map(|one| &*one.name)
    }

    pub fn is_member(&self, key: PublicKey) -> bool {
        self.name(key).is_some()
    }

    /// Whether this member may do this here. `None` until the stick has said what a
    /// person chose.
    pub fn allows(&self, from: PublicKey, what: What) -> Option<Choice> {
        let choice = self.choice?;
        let choice = self.is_member(from).then_some(choice);
        Some(choice.unwrap_or_default().of(what))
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
    /// A person has to decide it.
    Question(Question),
    /// Accepted. It happens, whatever the chat does.
    Restart { is_seen: bool },
}

/// What a manager wants, and the id of the call that waits for the answer.
enum Question {
    Order {
        id: u32,
        from: PublicKey,
        order: PcOrder,
    },
    Session(Wanted),
}

impl Question {
    fn id(&self) -> u32 {
        match self {
            Question::Order { id, .. } | Question::Session(Wanted { id, .. }) => *id,
        }
    }

    fn from(&self) -> PublicKey {
        match self {
            Question::Order { from, .. } | Question::Session(Wanted { from, .. }) => *from,
        }
    }

    fn what(&self) -> What {
        match self {
            Question::Order { .. } => What::Operate,
            Question::Session(wanted) => wanted.what,
        }
    }

    fn wish(&self) -> RemoteWish {
        match self {
            Question::Order { order, .. } => RemoteWish::Order(*order),
            Question::Session(wanted) => RemoteWish::Session(wanted.what),
        }
    }
}

pub struct Here {
    /// Who sees this screen.
    pub shown: Shown,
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
    pub fn new(random: Random) -> Self {
        Here {
            shown: Shown::new(random),
            version: String::new(),
            state: None,
            has_chat: false,
            tells_until: None,
            looks: Vec::new(),
            count: 0,
            open: None,
            told: None,
            must_tell: false,
        }
    }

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

    /// What a new chat has to know.
    pub fn show_all(&self, now: Duration) -> impl Iterator<Item = Step> + use<> {
        let shown = self.shown.show().filter(|_| self.has_chat);
        shown.into_iter().chain(self.show(now))
    }

    /// What is open, for the chat. Without one, nothing: the next chat gets it.
    fn show(&self, now: Duration) -> Option<Step> {
        let open = self.open.as_ref().filter(|_| self.has_chat)?;
        let number = open.number;
        let from = open.name.clone();
        Some(Step::Chat(match &open.kind {
            Kind::Question(question) => {
                let left = open.until.saturating_sub(now);
                DevicesEvent::RemoteQuestion(Some(RemoteQuestion {
                    number,
                    from,
                    wish: question.wish(),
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
            Call::Open {
                what,
                layout,
                secret,
                instead,
            } => {
                let wanted = Wanted {
                    id,
                    from,
                    name: rules.name(from).unwrap_or_default().into(),
                    what,
                    layout: short_layout(layout),
                    secret,
                    instead,
                };
                return self.wants_session(wanted, rules, now);
            }
            Call::Why => {
                let end = Answer::Ended(self.shown.why(from));
                return Vec::from([Step::Answer(id, end)]);
            }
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
        steps.extend(match rules.allows(from, What::Operate) {
            None => refuse(id, RemoteRefusal::NotNow),
            Some(Choice::Never) => refuse(id, RemoteRefusal::Never),
            _ if is_busy => refuse(id, RemoteRefusal::NotNow),
            Some(Choice::Always) => self.accept(id, from, order, rules, now),
            Some(Choice::Ask) => self.question(Question::Order { id, from, order }, rules, now),
        });
        steps
    }

    /// A person here has to decide it.
    fn question(&mut self, question: Question, rules: &Rules, now: Duration) -> Vec<Step> {
        let name = rules.name(question.from()).unwrap_or_default();
        let asks = Step::Answer(question.id(), Answer::Asks);
        self.open(name, now + CARD, Kind::Question(question));
        [asks].into_iter().chain(self.show(now)).collect()
    }

    /// A manager wants to see this screen.
    fn wants_session(&mut self, wanted: Wanted, rules: &Rules, now: Duration) -> Vec<Step> {
        let id = wanted.id;
        let mut steps = Vec::from([Step::Log(format!(
            "remote: a manager wants {:?}",
            wanted.what
        ))]);
        // It has lost the connection and asks again, so nobody waits for the old card.
        let old = self.open.as_ref().and_then(|open| match &open.kind {
            Kind::Question(Question::Session(old)) if old.from == wanted.from => Some(old.id),
            _ => None,
        });
        let has_other_card = self.open.is_some() && old.is_none();
        let allowed = match rules.allows(wanted.from, wanted.what) {
            // This EvolOS cannot be used from elsewhere yet.
            _ if wanted.what == What::Operate => Err(RemoteRefusal::TooOld),
            None => Err(RemoteRefusal::NotNow),
            Some(Choice::Never) => Err(RemoteRefusal::Never),
            _ if has_other_card => Err(RemoteRefusal::NotNow),
            Some(choice) => self.is_free_for(&wanted, rules).map(|()| choice),
        };
        let choice = match allowed {
            Ok(choice) => choice,
            Err(why) => {
                steps.extend(refuse(id, why));
                return steps;
            }
        };
        if let Some(old) = old {
            steps.extend(self.end_question(old, RemoteRefusal::NotNow));
        }
        steps.extend(match choice {
            Choice::Always => self.show_screen(wanted, rules, now),
            _ => self.question(Question::Session(wanted), rules, now),
        });
        steps
    }

    /// Whether nobody else is in the way of this manager.
    fn is_free_for(&self, wanted: &Wanted, rules: &Rules) -> Result<(), RemoteRefusal> {
        if wanted.instead {
            return Ok(());
        }
        if let Some(name) = self.shown.is_busy_for(wanted.from) {
            return Err(RemoteRefusal::Busy(name.into()));
        }
        match rules.looks_at {
            Some(there) => {
                let name = rules.name(there).unwrap_or_default();
                Err(RemoteRefusal::Elsewhere(name.into()))
            }
            None => Ok(()),
        }
    }

    /// Nobody has to agree to it any more.
    fn show_screen(&mut self, wanted: Wanted, rules: &Rules, now: Duration) -> Vec<Step> {
        if let Err(why) = self.is_free_for(&wanted, rules) {
            return refuse(wanted.id, why);
        }
        let choice = rules.allows(wanted.from, wanted.what).unwrap_or_default();
        let mut steps = Vec::from([Step::Log(format!("remote: agreed to {:?}", wanted.what))]);
        steps.extend(rules.looks_at.map(|_| Step::CloseLooker));
        steps.extend(self.shown.begin(wanted, choice, now));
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
        let is_it = |open: &mut Open| matches!(&open.kind, Kind::Question(one) if one.id() == id);
        let gone = self.open.take_if(is_it);
        let mut steps = self.shown.gone(id);
        steps.extend(gone.and_then(|_| self.question_is_over()));
        steps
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
            (Kind::Question(question), RemoteAnswer::No) => {
                let id = question.id();
                steps.extend(self.end_question(id, RemoteRefusal::No));
            }
            (Kind::Question(_), RemoteAnswer::Yes) => {
                let kind = self.open.take().map(|open| open.kind);
                steps.extend(self.question_is_over());
                steps.extend(match kind {
                    Some(Kind::Question(Question::Order { id, from, order })) => {
                        self.accept(id, from, order, rules, now)
                    }
                    Some(Kind::Question(Question::Session(wanted))) => {
                        self.show_screen(wanted, rules, now)
                    }
                    Some(Kind::Restart { .. }) | None => Vec::new(),
                });
            }
            (Kind::Question(_), RemoteAnswer::Seen)
            | (Kind::Restart { .. }, RemoteAnswer::No | RemoteAnswer::Yes) => {}
        }
        steps
    }

    /// Does what is due.
    pub fn go_on(&mut self, rules: &Rules, now: Duration) -> Vec<Step> {
        let mut steps = self.answer_looks(rules, now);
        steps.extend(self.go_on_with_open(rules, now));
        steps.extend(self.shown.go_on(rules, now));
        steps
    }

    fn go_on_with_open(&mut self, rules: &Rules, now: Duration) -> Vec<Step> {
        let Some(open) = &self.open else {
            return Vec::new();
        };
        let is_over = now >= open.until;
        match &open.kind {
            Kind::Question(question) => {
                let id = question.id();
                match rules.allows(question.from(), question.what()) {
                    Some(Choice::Never) => self.end_question(id, RemoteRefusal::Never),
                    _ if is_over => self.end_question(id, RemoteRefusal::NoAnswer),
                    _ => Vec::new(),
                }
            }
            Kind::Restart { .. } if is_over => {
                self.open = None;
                let line = "the chat does not answer, so this computer restarts without it";
                Vec::from([Step::Log(format!("remote: {line}")), Step::Restart])
            }
            Kind::Restart { .. } => Vec::new(),
        }
    }

    pub fn deadline(&self) -> Option<Duration> {
        let open = self.open.as_ref().map(|open| open.until);
        let is_asked = !self.looks.is_empty();
        let looks = is_asked.then(|| self.tells_until.unwrap_or_default());
        let shown = self.shown.deadline();
        open.into_iter().chain(looks).chain(shown).min()
    }
}

pub fn refuse(id: u32, why: RemoteRefusal) -> Vec<Step> {
    let line = format!("remote: refused: {}", refusal_word(&why));
    Vec::from([Step::Log(line), Step::Answer(id, Answer::Refused(why))])
}
