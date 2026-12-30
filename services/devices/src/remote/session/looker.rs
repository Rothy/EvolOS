//! A person here sees the screen of another computer, in the small cell `afar`.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{
    DevicesEvent, RemoteAway, RemoteEnd, RemoteRefusal, RemoteSecret, RemoteSide::Looker as SIDE,
    Seed, SessionEvent, SessionRequest, SessionStart, What,
};
use evolos_secure::Random;
use evolos_unit::{Answer, Call};

use super::{CHANNEL, ForRemote, GOODBYE, end_word, refusal_word, short_layout};
use crate::remote::Step;

/// For the answer to [`Call::Why`]. A person waits for it in front of the last picture.
const WHY: Duration = Duration::from_secs(2);

/// `DevicesRequest::OpenRemote`
pub struct Wish {
    pub id: u32,
    pub to: PublicKey,
    pub what: What,
    pub layout: String,
    pub instead: bool,
}

struct Session {
    /// Of the wish. `None` if nobody wants to hear of it any more.
    id: Option<u32>,
    to: PublicKey,
    what: What,
    secret: RemoteSecret,
    /// The number of the last call.
    call: Option<u32>,
    stage: Stage,
}

enum Stage {
    /// The other computer has not answered yet.
    Calling,
    /// It said yes, and the channel to the view is not here yet.
    Opening {
        until: Duration,
    },
    Runs,
    Ending {
        why: RemoteEnd,
        /// See `shown.rs`.
        is_own: bool,
        until: Duration,
    },
    /// The other computer is asked why it ended.
    Asking {
        until: Duration,
    },
}

pub struct Looker {
    random: Random,
    session: Option<Session>,
    /// It begins as soon as the last one is over.
    next: Option<Wish>,
    /// A view waits for a session.
    has_channel: bool,
}

impl Looker {
    pub fn new(random: Random) -> Self {
        Looker {
            random,
            session: None,
            next: None,
            has_channel: false,
        }
    }

    /// Which computer somebody here sees or wants to see.
    pub fn looks_at(&self) -> Option<PublicKey> {
        if let Some(next) = &self.next {
            return Some(next.to);
        }
        let session = self.session.as_ref()?;
        let is_over = matches!(session.stage, Stage::Ending { .. } | Stage::Asking { .. });
        (!is_over).then_some(session.to)
    }

    pub fn open(&mut self, wish: Wish, now: Duration) -> Vec<Step> {
        let mut steps = self.close(now);
        self.next = Some(wish);
        steps.extend(self.start_next());
        steps
    }

    fn start_next(&mut self) -> Vec<Step> {
        if self.session.is_some() {
            return Vec::new();
        }
        let Some(wish) = self.next.take() else {
            return Vec::new();
        };
        let mut secret = [0; 32];
        if !(self.random)(&mut secret) {
            let end = RemoteAway::Ended(RemoteEnd::Fault);
            return Vec::from([away(wish.id, end)]);
        }
        let secret = RemoteSecret(secret);
        self.session = Some(Session {
            id: Some(wish.id),
            to: wish.to,
            what: wish.what,
            secret: secret.clone(),
            call: None,
            stage: Stage::Calling,
        });
        let call = Call::Open {
            what: wish.what,
            layout: short_layout(wish.layout),
            secret,
            instead: wish.instead,
        };
        Vec::from([away(wish.id, RemoteAway::Calls), Step::Call(wish.to, call)])
    }

    /// The last call is on its way with this number. `None`: nobody knows where to.
    pub fn called(&mut self, id: Option<u32>) -> Vec<Step> {
        let Some(session) = &mut self.session else {
            return Vec::new();
        };
        session.call = id;
        match session.stage {
            _ if id.is_some() => Vec::new(),
            Stage::Asking { .. } => self.over(RemoteEnd::Line),
            _ => self.refused(RemoteRefusal::Unreachable),
        }
    }

    pub fn is_for(&self, call: u32) -> bool {
        let session = self.session.as_ref();
        session.is_some_and(|session| session.call == Some(call))
    }

    pub fn answered(&mut self, answer: Result<Answer, RemoteRefusal>, now: Duration) -> Vec<Step> {
        let Some(session) = &mut self.session else {
            return Vec::new();
        };
        match (&session.stage, answer) {
            (Stage::Calling, Ok(Answer::Asks)) => session.tell(RemoteAway::Asks).collect(),
            (Stage::Calling, Ok(Answer::Yes)) => {
                let until = now + CHANNEL;
                session.stage = Stage::Opening { until };
                let line = format!("remote: {:?} was accepted", session.what);
                let mut steps = Vec::from([Step::Log(line)]);
                steps.extend(session.tell(RemoteAway::Open(session.what)));
                if self.has_channel {
                    steps.extend(self.start());
                }
                steps
            }
            (Stage::Calling, Err(why)) => self.refused(why),
            // The other side cannot know this one.
            (Stage::Calling, Ok(Answer::Refused(RemoteRefusal::Unreachable))) => {
                self.refused(RemoteRefusal::NotNow)
            }
            (Stage::Calling, Ok(Answer::Refused(why))) => self.refused(why.heard()),
            (Stage::Calling, Ok(_)) => self.refused(RemoteRefusal::Unreachable),
            (Stage::Asking { .. }, Ok(Answer::Ended(Some(end)))) => self.over(end.heard()),
            (Stage::Asking { .. }, _) => self.over(RemoteEnd::Line),
            _ => Vec::new(),
        }
    }

    /// The channel to a new view is here. One for a session that has begun stays.
    pub fn connected(&mut self) -> Vec<Step> {
        self.has_channel = true;
        let stage = self.session.as_ref().map(|session| &session.stage);
        match stage {
            Some(Stage::Opening { .. }) => self.start(),
            _ => Vec::new(),
        }
    }

    /// The view that waited is gone.
    pub fn left(&mut self) {
        self.has_channel = false;
    }

    /// The view speaks to the other side from now on.
    fn start(&mut self) -> Vec<Step> {
        let Some(session) = &mut self.session else {
            return Vec::new();
        };
        let mut seed = [0; 32];
        if !(self.random)(&mut seed) {
            return self.over(RemoteEnd::Fault);
        }
        self.has_channel = false;
        session.stage = Stage::Runs;
        let start = SessionStart {
            secret: session.secret.clone(),
            seed: Seed(seed),
            what: session.what,
        };
        Vec::from([say(SessionRequest::Start(start))])
    }

    pub fn event(&mut self, event: SessionEvent, now: Duration) -> Vec<Step> {
        match event {
            SessionEvent::Works => Vec::new(),
            SessionEvent::Ended(RemoteEnd::Line) => self.ask_why(now),
            SessionEvent::Ended(end) => self.ended(end.heard()),
            // Only the other side has a screen to copy.
            SessionEvent::TooLarge => self.ended(RemoteEnd::Fault),
        }
    }

    /// The view of the session is gone.
    pub fn lost(&mut self) -> Vec<Step> {
        self.ended(RemoteEnd::Fault)
    }

    /// For this reason if there is no better one.
    fn ended(&mut self, end: RemoteEnd) -> Vec<Step> {
        let stage = self.session.as_ref().map(|session| &session.stage);
        match stage {
            Some(Stage::Runs | Stage::Ending { is_own: false, .. }) => self.over(end),
            Some(Stage::Ending { why, .. }) => self.over(why.clone()),
            _ => Vec::new(),
        }
    }

    /// The connection ended without a goodbye. The other side can still know more.
    fn ask_why(&mut self, now: Duration) -> Vec<Step> {
        let Some(session) = &mut self.session else {
            return Vec::new();
        };
        match &session.stage {
            // In the first case, the view has never spoken.
            Stage::Opening { .. } | Stage::Runs | Stage::Ending { is_own: false, .. } => {}
            _ => return self.ended(RemoteEnd::Line),
        }
        session.stage = Stage::Asking { until: now + WHY };
        let end = session.end_call(true);
        let call = Step::Call(session.to, Call::Why);
        end.into_iter().chain([call]).collect()
    }

    /// The connection of the session with this number, see `Act::Over`.
    pub fn line_over(&mut self, id: u32, why: RemoteEnd, now: Duration) -> Vec<Step> {
        let is_it = |one: &&mut Session| one.call == Some(id);
        let Some(session) = self.session.as_mut().filter(is_it) else {
            return Vec::new();
        };
        match (&session.stage, why) {
            (Stage::Runs, RemoteEnd::Line) => {
                session.stage = Stage::Ending {
                    why: RemoteEnd::Line,
                    is_own: false,
                    until: now + GOODBYE,
                };
                Vec::new()
            }
            (Stage::Runs, why) => Vec::from([session.end(why, now)]),
            (Stage::Opening { .. }, RemoteEnd::Line) => self.ask_why(now),
            (Stage::Opening { .. }, why) => self.over(why),
            _ => Vec::new(),
        }
    }

    /// A person here has seen enough, or does not want to wait.
    pub fn close(&mut self, now: Duration) -> Vec<Step> {
        let next = self.next.take();
        let mut steps: Vec<Step> = next
            .map(|next| away(next.id, RemoteAway::Ended(RemoteEnd::Closed)))
            .into_iter()
            .collect();
        steps.extend(match &mut self.session {
            None => Vec::new(),
            Some(session) => match session.stage {
                Stage::Runs => Vec::from([session.end(RemoteEnd::Closed, now)]),
                Stage::Ending { is_own: true, .. } => Vec::new(),
                _ => self.over(RemoteEnd::Closed),
            },
        });
        steps
    }

    /// The chat is gone, and its views with it. The next one knows nothing of them.
    pub fn chat_lost(&mut self, now: Duration) -> Vec<Step> {
        self.next = None;
        if let Some(session) = &mut self.session {
            session.id = None;
        }
        self.close(now)
    }

    /// Does what is due.
    pub fn go_on(&mut self, now: Duration) -> Vec<Step> {
        if self.deadline().is_none_or(|deadline| now < deadline) {
            return Vec::new();
        }
        let stage = self.session.as_ref().map(|session| &session.stage);
        match stage {
            Some(Stage::Opening { .. }) => self.over(RemoteEnd::Fault),
            Some(Stage::Asking { .. }) => self.over(RemoteEnd::Line),
            Some(Stage::Ending { is_own: false, .. }) => self.ask_why(now),
            Some(Stage::Ending { why, .. }) => {
                let why = why.clone();
                // It does not end by itself.
                let session = self.session.as_mut();
                let cut = session.and_then(|session| session.end_call(false));
                cut.into_iter().chain(self.over(why)).collect()
            }
            Some(Stage::Calling | Stage::Runs) | None => Vec::new(),
        }
    }

    pub fn deadline(&self) -> Option<Duration> {
        match self.session.as_ref()?.stage {
            Stage::Opening { until } | Stage::Ending { until, .. } | Stage::Asking { until } => {
                Some(until)
            }
            // The call ends by itself.
            Stage::Calling | Stage::Runs => None,
        }
    }

    /// There was no session.
    fn refused(&mut self, why: RemoteRefusal) -> Vec<Step> {
        let Some(session) = self.session.take() else {
            return Vec::new();
        };
        let line = format!("remote: refused: {}", refusal_word(&why));
        let mut steps = Vec::from([Step::Log(line)]);
        steps.extend(session.tell(RemoteAway::Refused(why)));
        steps.extend(self.start_next());
        steps
    }

    fn over(&mut self, end: RemoteEnd) -> Vec<Step> {
        let Some(mut session) = self.session.take() else {
            return Vec::new();
        };
        let mut steps = Vec::from([Step::Cells(ForRemote::Drop(SIDE))]);
        steps.extend(session.end_call(true));
        steps.push(Step::Log(format!("remote: over: {}", end_word(&end))));
        steps.extend(session.tell(RemoteAway::Ended(end)));
        steps.extend(self.start_next());
        steps
    }
}

impl Session {
    fn tell(&self, state: RemoteAway) -> impl Iterator<Item = Step> + use<> {
        self.id.map(|id| away(id, state)).into_iter()
    }

    /// The view says goodbye with this reason.
    fn end(&mut self, why: RemoteEnd, now: Duration) -> Step {
        self.stage = Stage::Ending {
            why: why.clone(),
            is_own: true,
            until: now + GOODBYE,
        };
        say(SessionRequest::End(why))
    }

    fn end_call(&mut self, has_goodbye: bool) -> Option<Step> {
        let id = self.call.take()?;
        Some(Step::EndCall { id, has_goodbye })
    }
}

fn away(id: u32, state: RemoteAway) -> Step {
    Step::Chat(DevicesEvent::Away { id, state })
}

fn say(request: SessionRequest) -> Step {
    Step::Cells(ForRemote::Say(SIDE, request))
}
