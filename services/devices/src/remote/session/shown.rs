//! A manager sees the screen of this computer or operates it, through the small cell
//! `remote`.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{
    Choice, DevicesEvent, MAX_MANAGERS, RemoteEnd, RemoteRefusal, RemoteSecret, RemoteSession,
    RemoteSide::Shown as SIDE, Seed, SessionEvent, SessionRequest, SessionStart, Visit, What,
};
use evolos_secure::Random;
use evolos_unit::Answer;

use super::{CHANNEL, ForRemote, GOODBYE};
use crate::remote::{Rules, Step, here::refuse};

/// Until the cell `remote` has its copy of the screen. Whoever asked waits for eight
/// seconds, and the way to here needs some of them.
const WORKS: Duration = Duration::from_secs(5);

/// What a manager asked for.
pub struct Wanted {
    /// Of its question.
    pub id: u32,
    pub from: PublicKey,
    /// The name of that manager in the unit.
    pub name: String,
    pub what: What,
    pub layout: String,
    pub secret: RemoteSecret,
    pub instead: bool,
}

struct Session {
    wanted: Wanted,
    /// What a person had chosen when it began.
    choice: Choice,
    /// It works until then, or it comes to nothing.
    works_by: Duration,
    stage: Stage,
}

enum Stage {
    /// Another one has to end first.
    Waiting,
    /// The manager starts the cell.
    Opening {
        until: Duration,
    },
    /// The cell gets its copy of the screen.
    Starting,
    Runs {
        since: Duration,
    },
    Ending {
        since: Duration,
        why: RemoteEnd,
        /// This side ended it. Otherwise only the connection is gone, and somebody can
        /// still say why.
        is_own: bool,
        until: Duration,
    },
}

pub struct Shown {
    random: Random,
    session: Option<Session>,
    /// It takes over as soon as the last one is over.
    next: Option<Session>,
    /// Channels that are still to come. Only the last one is for the newest session.
    owed: u32,
    /// How the last session of each manager ended, the newest one last.
    ends: Vec<(PublicKey, RemoteEnd)>,
    /// Milliseconds since 1970 at which the clock of all cells began.
    started: Option<u64>,
}

impl Shown {
    pub fn new(random: Random) -> Self {
        Shown {
            random,
            session: None,
            next: None,
            owed: 0,
            ends: Vec::new(),
            started: None,
        }
    }

    pub fn set_time(&mut self, started: u64) {
        self.started = Some(started);
    }

    /// The name of somebody else who is here now.
    pub fn is_busy_for(&self, from: PublicKey) -> Option<&str> {
        let is_there = |one: &&Session| !matches!(one.stage, Stage::Ending { .. });
        let session = self.session.as_ref().filter(is_there);
        let holder = &self.next.as_ref().or(session)?.wanted;
        (holder.from != from).then_some(&holder.name)
    }

    /// Somebody may see this screen now. Whoever is here goes first.
    pub fn begin(&mut self, wanted: Wanted, choice: Choice, now: Duration) -> Vec<Step> {
        let mut steps = Vec::new();
        if let Some(old) = self.next.take() {
            steps.extend(refuse(old.wanted.id, displaced(&old.wanted, &wanted)));
        }
        match &self.session {
            Some(old) if old.has_begun() => {
                let why = match old.wanted.from == wanted.from {
                    // It would not ask again if it still saw something.
                    true => RemoteEnd::Line,
                    false => RemoteEnd::Replaced(wanted.name.clone()),
                };
                steps.extend(self.end(why, now));
            }
            Some(old) => {
                let why = displaced(&old.wanted, &wanted);
                steps.extend(self.cancel(Some(why)));
            }
            None => {}
        }
        self.next = Some(Session {
            wanted,
            choice,
            works_by: now + WORKS,
            stage: Stage::Waiting,
        });
        steps.extend(self.start_next(now));
        steps
    }

    fn start_next(&mut self, now: Duration) -> Option<Step> {
        if self.session.is_some() {
            return None;
        }
        let next = self.next.take()?;
        let until = next.works_by.min(now + CHANNEL);
        let what = next.wanted.what;
        self.session = Some(Session {
            stage: Stage::Opening { until },
            ..next
        });
        self.owed += 1;
        Some(Step::Cells(ForRemote::Open(what)))
    }

    /// A channel to the cell `remote` is here.
    pub fn connected(&mut self) -> Vec<Step> {
        self.owed = self.owed.saturating_sub(1);
        let is_for = |one: &&mut Session| matches!(one.stage, Stage::Opening { .. });
        let Some(session) = self.session.as_mut().filter(is_for) else {
            return Vec::new();
        };
        if self.owed > 0 {
            return Vec::new();
        }
        let mut seed = [0; 32];
        if !(self.random)(&mut seed) {
            return self.cancel(Some(RemoteRefusal::NotNow));
        }
        session.stage = Stage::Starting;
        let start = SessionStart {
            secret: session.wanted.secret.clone(),
            seed: Seed(seed),
            what: session.wanted.what,
        };
        Vec::from([say(SessionRequest::Start(start))])
    }

    pub fn event(&mut self, event: SessionEvent, now: Duration) -> Vec<Step> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        match (&session.stage, event) {
            (Stage::Starting, SessionEvent::Works) => self.works(now),
            (Stage::Starting, SessionEvent::TooLarge) => self.cancel(Some(RemoteRefusal::TooLarge)),
            (Stage::Starting, SessionEvent::Ended(_)) => self.cancel(Some(RemoteRefusal::NotNow)),
            (_, SessionEvent::Ended(end)) => self.over(end.heard(), true, now),
            (_, SessionEvent::TooLarge) => self.over(RemoteEnd::Fault, true, now),
            (_, SessionEvent::Works) => Vec::new(),
        }
    }

    /// The manager hears its yes, and from now on it sees this screen.
    fn works(&mut self, now: Duration) -> Vec<Step> {
        let Some(session) = &mut self.session else {
            return Vec::new();
        };
        session.stage = Stage::Runs { since: now };
        let Wanted {
            id,
            from,
            what,
            ref name,
            ..
        } = session.wanted;
        self.ends.retain(|(who, _)| *who != from);
        let began = self.started.map(|started| {
            let passed = u64::try_from(now.as_millis()).unwrap_or(u64::MAX);
            started.saturating_add(passed) / 1000
        });
        let visit = Visit {
            began,
            seconds: None,
            who: from,
            name: name.clone(),
            what,
            end: None,
        };
        let mut steps = Vec::from([
            Step::Answer(id, Answer::Yes),
            Step::Log(format!("remote: begins: {what:?}")),
            Step::VisitBegins(visit),
        ]);
        steps.extend(self.show());
        steps
    }

    /// For the chat, if somebody sees this screen.
    pub fn show(&self) -> Option<Step> {
        let session = self.session.as_ref().filter(|one| one.has_begun())?;
        Some(session.tell(None))
    }

    /// The small cell is gone. If a person stopped it, [`Shown::stopped`] came before.
    pub fn lost(&mut self, now: Duration) -> Vec<Step> {
        match &self.session {
            Some(session) if session.has_begun() => self.over(RemoteEnd::Fault, true, now),
            Some(session) if matches!(session.stage, Stage::Starting) => {
                self.cancel(Some(RemoteRefusal::NotNow))
            }
            _ => Vec::new(),
        }
    }

    /// The connection of the session with this number, see `Act::Over`.
    pub fn line_over(&mut self, id: u32, why: RemoteEnd, now: Duration) -> Vec<Step> {
        let Some(session) = self.session.as_mut().filter(|one| one.wanted.id == id) else {
            return Vec::new();
        };
        match (&session.stage, why) {
            (&Stage::Runs { since }, RemoteEnd::Line) => {
                session.stage = Stage::Ending {
                    since,
                    why: RemoteEnd::Line,
                    is_own: false,
                    until: now + GOODBYE,
                };
                Vec::new()
            }
            (Stage::Runs { .. }, why) => self.end(why, now).into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// Whoever asked does not wait any more.
    pub fn gone(&mut self, id: u32) -> Vec<Step> {
        self.next.take_if(|next| next.wanted.id == id);
        match &self.session {
            Some(session) if session.wanted.id == id && !session.has_begun() => self.cancel(None),
            _ => Vec::new(),
        }
    }

    /// A person here closed it in the chat.
    pub fn stop(&mut self, now: Duration) -> Vec<Step> {
        match &self.session {
            Some(session) if session.has_begun() => {
                let end = self.end(RemoteEnd::StoppedThere, now);
                end.into_iter().collect()
            }
            Some(_) => self.cancel(Some(RemoteRefusal::No)),
            None => Vec::new(),
        }
    }

    /// Whoever operates this computer closed it here, see `DevicesRequest::CloseFromAfar`.
    /// The other side and the visit say `Closed`, and nobody here is asked what should be
    /// allowed from now on. Before it has begun, nobody can have clicked there, so that
    /// click was for the one before.
    pub fn close_from_afar(&mut self, now: Duration) -> Vec<Step> {
        self.end(RemoteEnd::Closed, now).into_iter().collect()
    }

    /// A person here stopped it at the frame of the screen, and the small cell is gone
    /// already or will be in a moment.
    pub fn stopped(&mut self, now: Duration) -> Vec<Step> {
        match &self.session {
            Some(session) if session.has_begun() => self.over(RemoteEnd::StoppedThere, true, now),
            Some(_) => self.cancel(Some(RemoteRefusal::No)),
            None => Vec::new(),
        }
    }

    /// How the last session of this manager ended. `None`: it goes on, or nobody knows.
    pub fn why(&self, from: PublicKey) -> Option<RemoteEnd> {
        let session = self.session.as_ref().filter(|one| one.wanted.from == from);
        match session.map(|session| &session.stage) {
            Some(Stage::Runs { .. }) => None,
            Some(Stage::Ending { why, .. }) => Some(why.clone()),
            _ => {
                let mut ends = self.ends.iter();
                let (_, end) = ends.find(|(who, _)| *who == from)?;
                Some(end.clone())
            }
        }
    }

    /// Does what is due.
    pub fn go_on(&mut self, rules: &Rules, now: Duration) -> Vec<Step> {
        let mut steps = Vec::new();
        if let Some(next) = self.next.take_if(|next| next.why_not(rules).is_some()) {
            steps.extend(refuse(next.wanted.id, next.refusal(rules)));
        }
        steps.extend(match &self.session {
            None => Vec::new(),
            Some(session) => match (&session.stage, session.why_not(rules)) {
                (Stage::Runs { .. }, Some(why)) => self.end(why, now).into_iter().collect(),
                (Stage::Opening { .. } | Stage::Starting, Some(_)) => {
                    self.cancel(Some(session.refusal(rules)))
                }
                (Stage::Opening { until }, None) if now >= *until => {
                    self.owed = 0;
                    self.cancel(Some(RemoteRefusal::NotNow))
                }
                (Stage::Starting, None) if now >= session.works_by => {
                    self.cancel(Some(RemoteRefusal::NotNow))
                }
                (Stage::Ending { until, .. }, _) if now >= *until => {
                    self.over(RemoteEnd::Line, false, now)
                }
                _ => Vec::new(),
            },
        });
        steps.extend(self.start_next(now));
        steps
    }

    pub fn deadline(&self) -> Option<Duration> {
        let session = self.session.as_ref()?;
        match session.stage {
            Stage::Opening { until } | Stage::Ending { until, .. } => Some(until),
            Stage::Starting => Some(session.works_by),
            Stage::Waiting | Stage::Runs { .. } => None,
        }
    }

    /// The small cell says goodbye with this reason.
    fn end(&mut self, why: RemoteEnd, now: Duration) -> Option<Step> {
        let session = self.session.as_mut()?;
        let Stage::Runs { since } = session.stage else {
            return None;
        };
        session.stage = Stage::Ending {
            since,
            why: why.clone(),
            is_own: true,
            until: now + GOODBYE,
        };
        Some(say(SessionRequest::End(why)))
    }

    /// It has not begun, and it will not. Without a reason, nobody waits for one.
    fn cancel(&mut self, why: Option<RemoteRefusal>) -> Vec<Step> {
        let Some(session) = self.session.take() else {
            return Vec::new();
        };
        let mut steps = close();
        steps.extend(
            why.into_iter()
                .flat_map(|why| refuse(session.wanted.id, why)),
        );
        steps
    }

    /// The end, for this reason if there is no better one. Without a goodbye, the
    /// connection ends at once.
    fn over(&mut self, why: RemoteEnd, has_goodbye: bool, now: Duration) -> Vec<Step> {
        let Some(session) = self.session.take() else {
            return Vec::new();
        };
        let (since, end) = match &session.stage {
            Stage::Ending {
                since,
                why,
                is_own: true,
                ..
            } => (*since, why.clone()),
            Stage::Ending { since, .. } | Stage::Runs { since } => (*since, why),
            // Nobody has seen anything yet.
            Stage::Waiting | Stage::Opening { .. } | Stage::Starting => {
                self.session = Some(session);
                return Vec::new();
            }
        };
        let seconds = now.saturating_sub(since).as_secs();
        let from = session.wanted.from;
        self.ends.retain(|(who, _)| *who != from);
        if self.ends.len() >= MAX_MANAGERS {
            self.ends.remove(0);
        }
        self.ends.push((from, end.clone()));
        let mut steps = close();
        steps.extend([
            Step::EndCall {
                id: session.wanted.id,
                has_goodbye,
            },
            Step::Log(format!("remote: over: {}", end.word())),
            Step::VisitEnds {
                seconds: seconds.try_into().unwrap_or(u32::MAX),
                end: end.clone(),
            },
            session.tell(Some(end)),
        ]);
        steps.extend(self.start_next(now));
        steps
    }
}

impl Session {
    /// The manager has seen something.
    fn has_begun(&self) -> bool {
        matches!(self.stage, Stage::Runs { .. } | Stage::Ending { .. })
    }

    /// Whether this manager may do less now than at the start.
    fn why_not(&self, rules: &Rules) -> Option<RemoteEnd> {
        if !rules.is_member(self.wanted.from) {
            return Some(RemoteEnd::Unit);
        }
        let is_less = rules.allows(self.wanted.from, self.wanted.what)? < self.choice;
        is_less.then_some(RemoteEnd::Choice)
    }

    /// For one that has not begun and may do less now. If somebody here only has to agree
    /// from now on, the next try gets a card.
    fn refusal(&self, rules: &Rules) -> RemoteRefusal {
        match rules.allows(self.wanted.from, self.wanted.what) {
            Some(Choice::Never) => RemoteRefusal::Never,
            _ => RemoteRefusal::NotNow,
        }
    }

    fn tell(&self, end: Option<RemoteEnd>) -> Step {
        Step::Chat(DevicesEvent::Session(RemoteSession {
            with: self.wanted.name.clone(),
            what: self.wanted.what,
            layout: self.wanted.layout.clone(),
            end,
        }))
    }
}

/// For somebody who still waits, while this one goes first.
fn displaced(old: &Wanted, new: &Wanted) -> RemoteRefusal {
    match old.from == new.from {
        true => RemoteRefusal::NotNow,
        false => RemoteRefusal::Busy(new.name.clone()),
    }
}

fn say(request: SessionRequest) -> Step {
    Step::Cells(ForRemote::Say(SIDE, request))
}

fn close() -> Vec<Step> {
    Vec::from([ForRemote::Close, ForRemote::Drop(SIDE)].map(Step::Cells))
}
