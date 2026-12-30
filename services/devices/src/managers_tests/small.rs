//! The manager of the cells, the display and both small cells of a session, as far as the
//! cell `devices` notices them. The connection between the small cells is the one of the
//! fake network, and they talk only if both know the same secret.

use evolos_protocol::{
    FIRST_ACCEPTED, RemoteEnd, RemoteSecret, RemoteSide, SessionEvent, SessionRequest,
};
use serde::{Deserialize, Serialize};

use super::Home;
use crate::ForRemote;

use RemoteSide::{Looker, Shown};

/// `remote` or `afar`.
#[derive(Default)]
struct Small {
    secret: Option<RemoteSecret>,
    /// The other side has proved who it is.
    is_sure: bool,
    has_ended: bool,
}

/// Of one computer.
#[derive(Default)]
pub(crate) struct SmallCells {
    remote: Option<Small>,
    /// The view that shows another computer.
    afar: Option<Small>,
    /// Connections that belong to a small cell now, with their numbers.
    passed: Vec<(u32, RemoteSide)>,
    /// They do not do what they are told any more.
    pub hang: bool,
}

#[derive(Serialize, Deserialize)]
enum Talk {
    Hello(RemoteSecret),
    Picture,
    Bye(RemoteEnd),
}

impl SmallCells {
    fn of(&mut self, side: RemoteSide) -> &mut Option<Small> {
        match side {
            Shown => &mut self.remote,
            Looker => &mut self.afar,
        }
    }

    pub fn has_line(&self, id: u32) -> bool {
        self.passed.iter().any(|(of, _)| *of == id)
    }

    /// Its connection is gone, and nobody tells it.
    pub fn forget(&mut self, id: u32) {
        self.passed.retain(|(of, _)| *of != id);
    }

    fn side_of(&self, id: u32) -> Option<RemoteSide> {
        let mut passed = self.passed.iter();
        passed.find(|(of, _)| *of == id).map(|(_, side)| *side)
    }

    fn line(&self, side: RemoteSide) -> Option<u32> {
        let mut passed = self.passed.iter();
        passed.rfind(|(_, of)| *of == side).map(|(id, _)| *id)
    }
}

impl Home {
    /// A person opens the view for another computer.
    pub fn open_view(&mut self, at: usize) {
        self.channel(at, Looker);
    }

    fn channel(&mut self, at: usize, side: RemoteSide) {
        let now = self.now_of(at);
        let effects = self.pcs[at].center.session_connected(side, now);
        self.follow(at, effects);
    }

    fn small_says(&mut self, at: usize, side: RemoteSide, event: SessionEvent) {
        let small = self.pcs[at].small.of(side);
        let is_end = matches!(event, SessionEvent::Ended(_));
        if let Some(small) = small.as_mut().filter(|small| !small.has_ended) {
            small.has_ended = is_end;
            let now = self.now_of(at);
            let effects = self.pcs[at].center.session(side, event, now);
            self.follow(at, effects);
        }
    }

    pub(super) fn for_remote(&mut self, at: usize, what: ForRemote) {
        match what {
            ForRemote::Open(_) => {
                self.end_remote(at);
                self.pcs[at].small.remote = Some(Small::default());
                self.channel(at, Shown);
            }
            ForRemote::Close => self.end_remote(at),
            ForRemote::Say(side, SessionRequest::Start(start)) => {
                let small = self.pcs[at].small.of(side).get_or_insert_default();
                assert!(small.secret.is_none(), "it starts once");
                small.secret = Some(start.secret.clone());
                match side {
                    Shown => self.small_says(at, side, SessionEvent::Works),
                    Looker => self.talk(at, side, &Talk::Hello(start.secret)),
                }
            }
            ForRemote::Say(side, SessionRequest::End(why)) => {
                if !self.pcs[at].small.hang {
                    self.talk(at, side, &Talk::Bye(why.clone()));
                    self.small_says(at, side, SessionEvent::Ended(why));
                }
            }
            ForRemote::Drop(side) => *self.pcs[at].small.of(side) = None,
        }
    }

    /// This connection belongs to a small cell now, if it is still there.
    pub(super) fn hand_over(&mut self, at: usize, id: u32) {
        let side = if id >= FIRST_ACCEPTED { Shown } else { Looker };
        if self.pcs[at].lines.contains_key(&id) {
            self.pcs[at].small.passed.push((id, side));
        }
    }

    fn talk(&mut self, at: usize, side: RemoteSide, talk: &Talk) {
        let line = self.pcs[at].small.line(side);
        let end = line.and_then(|id| self.pcs[at].lines.get(&id).copied());
        if let Some((other, id)) = end {
            let data = postcard::to_allocvec(talk).unwrap();
            self.small_hears(other, id, &data);
        }
    }

    /// What arrives on a connection that was passed on.
    fn small_hears(&mut self, at: usize, id: u32, data: &[u8]) {
        let side = self.pcs[at].small.side_of(id).expect("it is passed on");
        let Some(small) = self.pcs[at].small.of(side) else {
            return;
        };
        match postcard::from_bytes(data).unwrap() {
            Talk::Hello(secret) => {
                assert_eq!(Some(&secret), small.secret.as_ref());
                small.is_sure = true;
                self.talk(at, side, &Talk::Picture);
            }
            Talk::Picture => {
                small.is_sure = true;
                self.small_says(at, side, SessionEvent::Works);
            }
            Talk::Bye(end) => self.small_says(at, side, SessionEvent::Ended(end.heard())),
        }
    }

    /// A connection of this computer has ended.
    pub(super) fn small_line_ended(&mut self, at: usize, id: u32) {
        let small = &mut self.pcs[at].small;
        let Some(side) = small.side_of(id) else {
            return;
        };
        let is_current = small.line(side) == Some(id);
        small.forget(id);
        if is_current && !small.hang {
            self.small_says(at, side, SessionEvent::Ended(RemoteEnd::Line));
        }
    }

    /// The network ends its connection too.
    fn end_remote(&mut self, at: usize) {
        self.pcs[at].small.remote = None;
        if let Some(id) = self.pcs[at].small.line(Shown) {
            self.cut(at, id);
        }
    }

    /// This small cell ends without a word. All its channels close at once.
    pub fn crash(&mut self, at: usize, side: RemoteSide) {
        *self.pcs[at].small.of(side) = None;
        let line = self.pcs[at].small.line(side);
        let now = self.now_of(at);
        let effects = self.pcs[at].center.session_lost(side, now);
        self.follow(at, effects);
        if let Some(id) = line {
            self.cut(at, id);
        }
    }

    /// A person stops it at the frame of the screen.
    pub fn stop_showing(&mut self, at: usize) {
        let now = self.now_of(at);
        let effects = self.pcs[at].center.remote_stopped(now);
        self.follow(at, effects);
        self.end_remote(at);
    }

    /// The computer that somebody sees here at this moment.
    pub fn sees(&self, at: usize) -> Option<usize> {
        let small = &self.pcs[at].small;
        let afar = small.afar.as_ref()?;
        let (there, id) = *self.pcs[at].lines.get(&small.line(Looker)?)?;
        let other = &self.pcs[there].small;
        let remote = other.remote.as_ref()?;
        let is_whole = afar.is_sure && remote.is_sure && other.line(Shown) == Some(id);
        (is_whole && !afar.has_ended && !remote.has_ended).then_some(there)
    }

    /// The line of a session breaks for both.
    pub fn break_session(&mut self, at: usize) {
        let id = self.pcs[at]
            .small
            .line(Looker)
            .expect("somebody looks here");
        self.cut(at, id);
    }

    /// Nothing of a session is left on any computer.
    pub fn assert_no_sessions(&self) {
        for (at, pc) in self.pcs.iter().enumerate() {
            let small = &pc.small;
            assert!(small.remote.is_none() && small.afar.is_none(), "{at}");
            assert!(small.passed.is_empty(), "{at}: {:?}", small.passed);
        }
    }
}
