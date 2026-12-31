//! A session: a manager of the unit sees the screen of another computer. Each
//! computer has at most one on each [`RemoteSide`]:
//! docs/adr/0073-operate-another-evolos.md
//!
//! [`RemoteEnd`] and [`RemoteSecret`] travel between two EvolOS that can have
//! different versions, and [`Visit`] is on the stick. So their bytes stay, and new
//! variants come at the end.

use alloc::string::String;
use core::fmt;
use evolos_device::PublicKey;
use serde::{Deserialize, Serialize};

use crate::{RemoteRefusal, Seed, What, remote::name_text};

/// Bytes in the name of a keyboard layout, such as "german".
pub const MAX_LAYOUT: usize = 16;
/// Visits that a computer remembers.
pub const MOST_VISITS: usize = 50;
/// Visits in one [`crate::DevicesEvent::Visits`].
pub const VISITS_PER_MESSAGE: usize = 6;

/// What a computer is in a session. It can be both at the same time, in two sessions:
/// whoever uses it from elsewhere may look at a third one from there. But a computer
/// that looks lets nobody new in without `instead`, so nobody can look in a circle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoteSide {
    /// Its screen is shown, by the cell `remote`.
    Shown,
    /// Somebody at it looks, at the cell `afar` in a view.
    Looker,
}

/// Why a session is over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoteEnd {
    /// The person who looked closed it.
    Closed,
    /// Somebody stopped it at the computer that was shown.
    StoppedThere,
    /// The manager with this name took over. Empty for the one that started the unit.
    /// From another computer, it is content of a stranger.
    Replaced(String),
    /// The computer that was shown allows less now.
    Choice,
    /// Both are not in the same unit any more.
    Unit,
    /// The connection between both ended.
    Line,
    /// Something in one of both did not work.
    Fault,
}

impl RemoteEnd {
    /// As the other computer said it. Whatever its name was, it is short now and harmless
    /// to show. Both small cells do this before they pass it on, because a long one would
    /// not fit into a message.
    pub fn heard(self) -> RemoteEnd {
        match self {
            RemoteEnd::Replaced(name) => RemoteEnd::Replaced(name_text(&name)),
            other => other,
        }
    }

    /// For the log, so without the name.
    pub fn word(&self) -> &'static str {
        match self {
            RemoteEnd::Closed => "Closed",
            RemoteEnd::StoppedThere => "StoppedThere",
            RemoteEnd::Replaced(_) => "Replaced",
            RemoteEnd::Choice => "Choice",
            RemoteEnd::Unit => "Unit",
            RemoteEnd::Line => "Line",
            RemoteEnd::Fault => "Fault",
        }
    }
}

/// Only the two small cells of one session know it, and the cells `devices` that made
/// it and passed it on. A new one for each session.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteSecret(pub [u8; 32]);

/// Says nothing about the secret, wherever this is printed.
impl fmt::Debug for RemoteSecret {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("RemoteSecret")
    }
}

/// A session at the computer that is shown. Its chat says so above everything.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteSession {
    /// The name of the manager in the unit, empty for the one that started it.
    pub with: String,
    pub what: What,
    /// The keyboard layout there, at most [`MAX_LAYOUT`] bytes. It is for each key that
    /// comes from there, so the letters are the ones on the keys that the person sees. If
    /// this EvolOS does not know it, its own one counts.
    pub layout: String,
    /// `None`: it goes on.
    pub end: Option<RemoteEnd>,
}

/// How far a session is at the manager that asked for it. Each
/// [`crate::DevicesRequest::OpenRemote`] gets one `Refused` or one `Ended`, and nothing
/// after it. If the chat is slow, only the newest state comes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoteAway {
    /// The other computer is called now.
    Calls,
    /// Somebody there has to agree first. It can take a minute.
    Asks,
    /// The other computer agreed. The picture follows in the view.
    Open(What),
    /// The end: there was no session.
    Refused(RemoteRefusal),
    /// The end. After [`RemoteEnd::Line`], the cell `devices` first asks the other
    /// computer why. If it does not know it within two seconds, this says `Line`. So the
    /// view can show its last picture for a moment before this comes.
    Ended(RemoteEnd),
}

/// One session, as the computer that was shown remembers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit {
    /// Seconds since 1970 on the clock on the wall. `None` without a clock.
    pub began: Option<u64>,
    /// How long it was. `None`: it goes on, or the computer lost its power, or the cell
    /// that writes this ended before.
    pub seconds: Option<u32>,
    pub who: PublicKey,
    /// Its name in the unit at that time, empty for the one that started it.
    pub name: String,
    pub what: What,
    /// `None` as long as there are no [`Visit::seconds`].
    pub end: Option<RemoteEnd>,
}

/// From the cell `devices` to the small cell of a session, on
/// [`crate::Service::Session`]: `remote` at the computer that is shown, or `afar` in
/// the view of the one that looks.
///
/// The channel and the wish for the session come from two cells and have no common
/// order, so `devices` waits up to two seconds for the channel. A new channel is for the
/// next session of its side and never touches one that has begun. Of two that wait, the
/// newer one counts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionRequest {
    /// Comes first and once. `remote` gets it to find out whether it
    /// [`SessionEvent::Works`], and `afar` only after the yes of the other computer,
    /// because it speaks at once and then waits only a few seconds for an answer.
    Start(SessionStart),
    /// Say goodbye to the other side with this reason. Then comes
    /// [`SessionEvent::Ended`]. Whoever sends this waits for it a second at most.
    End(RemoteEnd),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStart {
    /// The same on both sides.
    pub secret: RemoteSecret,
    /// For the random numbers of this cell, which has no other source. Never the same
    /// on both sides.
    pub seed: Seed,
    pub what: What,
}

/// The answer to [`SessionRequest`].
///
/// If the channel closes before `Ended` or `TooLarge`, the small cell is gone. At the
/// computer that is shown, `devices` then first reads what the manager has said: after
/// [`crate::FromManager::RemoteStopped`], a person stopped it. Otherwise it is
/// [`RemoteEnd::Fault`].
///
/// These events say how a session ended. That the connection is `Closed` can arrive
/// before them, and then they still have a second to come.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionEvent {
    /// From `remote`: it has the copy of the screen, so the manager may hear a yes.
    /// From `afar`: the other side has proved that it knows the secret.
    Works,
    /// The end, see [`RemoteEnd::heard`]. `remote` ends after it. `afar` goes on and
    /// shows the last picture until the chat closes its view, also if `devices` is gone.
    Ended(RemoteEnd),
    /// The end, only from `remote` and in place of `Works`: there is no copy of a
    /// screen of this size.
    TooLarge,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DevicesEvent, DevicesRequest, MAX_UNIT_NAME, link::encode, remote::RemoteRefusal};
    use alloc::{format, vec, vec::Vec};
    use evolos_cell::api::MAX_MESSAGE;

    const KEY: PublicKey = PublicKey([0xFF; 32]);

    fn name() -> String {
        "x".repeat(MAX_UNIT_NAME)
    }

    fn longest() -> Visit {
        Visit {
            began: Some(u64::MAX),
            seconds: Some(u32::MAX),
            who: KEY,
            name: name(),
            what: What::Operate,
            end: Some(RemoteEnd::Replaced(name())),
        }
    }

    /// They are on their way to other versions.
    #[test]
    fn the_bytes_of_an_end_stay_as_they_are() {
        let ends: [(RemoteEnd, &[u8]); 7] = [
            (RemoteEnd::Closed, &[0]),
            (RemoteEnd::StoppedThere, &[1]),
            (RemoteEnd::Replaced("Study".into()), b"\x02\x05Study"),
            (RemoteEnd::Choice, &[3]),
            (RemoteEnd::Unit, &[4]),
            (RemoteEnd::Line, &[5]),
            (RemoteEnd::Fault, &[6]),
        ];
        for (end, expected) in ends {
            assert_eq!(encode(&end), expected, "{end:?}");
            assert_eq!(postcard::from_bytes(expected), Ok(end));
        }
    }

    /// They are on the stick.
    #[test]
    fn the_bytes_of_a_visit_stay_as_they_are() {
        let mut visit = Visit {
            began: Some(300),
            seconds: Some(7),
            who: PublicKey([9; 32]),
            name: "Study".into(),
            what: What::See,
            end: Some(RemoteEnd::Closed),
        };
        let who = [9; 32];
        let expected = [&[1, 0xAC, 2, 1, 7], &who[..], b"\x05Study\x00\x01\x00"].concat();
        assert_eq!(encode(&visit), expected);
        (visit.began, visit.seconds, visit.end) = (None, None, None);
        let expected = [&[0, 0], &who[..], b"\x05Study\x00\x00"].concat();
        assert_eq!(encode(&visit), expected);
        assert_eq!(postcard::from_bytes(&expected), Ok(visit));
    }

    #[test]
    fn a_name_from_another_computer_is_short_and_harmless() {
        let heard = |name: String| match RemoteEnd::Replaced(name).heard() {
            RemoteEnd::Replaced(name) => name,
            other => panic!("{other:?}"),
        };
        assert_eq!(heard("Büro 2".into()), "Büro 2");
        assert_eq!(heard("a\nb\u{7}\u{202E}c".into()), "abc");
        let long = heard("ä".repeat(9000));
        assert_eq!(long, "ä".repeat(MAX_UNIT_NAME / 2));
        assert!(encode(&SessionEvent::Ended(RemoteEnd::Replaced(long))).len() <= MAX_MESSAGE);
        assert_eq!(RemoteEnd::Choice.heard(), RemoteEnd::Choice);
        for refusal in [RemoteRefusal::Busy, RemoteRefusal::Elsewhere] {
            assert_eq!(refusal("a\nb".into()).heard(), refusal("ab".into()));
        }
        assert_eq!(RemoteRefusal::No.heard(), RemoteRefusal::No);
    }

    #[test]
    fn nobody_reads_the_secret_in_a_log() {
        let start = SessionRequest::Start(SessionStart {
            secret: RemoteSecret([77; 32]),
            seed: Seed([78; 32]),
            what: What::See,
        });
        let shown = format!("{start:?}");
        assert!(!shown.contains("77") && !shown.contains("78"), "{shown}");
    }

    #[test]
    fn the_longest_ones_fit_into_a_message() {
        let visits = DevicesEvent::Visits {
            visits: vec![longest(); VISITS_PER_MESSAGE],
            last: true,
        };
        let session = RemoteSession {
            with: name(),
            what: What::Operate,
            layout: "x".repeat(MAX_LAYOUT),
            end: Some(RemoteEnd::Replaced(name())),
        };
        let away = |state| DevicesEvent::Away {
            id: u32::MAX,
            state,
        };
        let events = [
            visits,
            DevicesEvent::Session(session),
            away(RemoteAway::Refused(RemoteRefusal::Busy(name()))),
            away(RemoteAway::Refused(RemoteRefusal::Elsewhere(name()))),
            away(RemoteAway::Ended(RemoteEnd::Replaced(name()))),
        ];
        for event in events {
            assert!(encode(&event).len() <= MAX_MESSAGE, "{event:?}");
        }
        let open = DevicesRequest::OpenRemote {
            id: u32::MAX,
            to: KEY,
            what: What::Operate,
            layout: "x".repeat(MAX_LAYOUT),
            instead: true,
        };
        assert!(encode(&open).len() <= MAX_MESSAGE);
    }

    /// `UNIT.DAT` has room for 128 KiB.
    #[test]
    fn all_visits_need_little_room_on_the_stick() {
        let all: Vec<Visit> = vec![longest(); MOST_VISITS];
        assert_eq!(encode(&all).len(), 6_701);
    }
}
