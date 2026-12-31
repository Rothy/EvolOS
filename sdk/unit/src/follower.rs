//! A part that runs where the devices are managed, until a person moves it. The
//! active manager keeps who runs it and its state: docs/adr/0051-units.md

use alloc::vec::Vec;
use evolos_device::PublicKey;
use serde::{Deserialize, Serialize};

use crate::{
    seat::Unreadable,
    talk::{PART, WINDOW},
};

/// Changes when an older EvolOS could not read it any more.
const VERSION: u8 = 1;

/// The parts of this kind. In messages between EvolOS, so new ones only at the
/// end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartName {
    Automation,
    /// Who can be operated, and where they are. It has no [`Follower`], only messages
    /// from the active manager to the others: `AboutComputers`.
    Computers,
    /// What a person at another manager wants from the active one, and what they see. It
    /// has no [`Follower`], only messages. Never send a [`Talk::Copy`] for it: an older
    /// EvolOS skips that and then ends the line at the first [`Talk::Part`].
    ///
    /// [`Talk::Copy`]: crate::talk::Talk::Copy
    /// [`Talk::Part`]: crate::talk::Talk::Part
    Desk,
}

/// What the active manager keeps of such a part, and what all others have a
/// copy of. Nobody votes about it: whoever has the devices decides.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Follower {
    /// `None`: where the devices are managed.
    active: Option<PublicKey>,
    /// Grows with each change of who runs it.
    number: u32,
    /// Only the part itself understands it.
    state: Vec<u8>,
}

impl Follower {
    /// Most bytes of the state of the part.
    pub const MOST_STATE: usize = 44_000;
    /// Most bytes of all of it. One window, so nobody has to ask for more parts.
    pub const MOST: usize = PART * WINDOW;

    /// From the stick or from the active manager. Nothing at all is a new one.
    pub fn read(data: &[u8]) -> Result<Follower, Unreadable> {
        let Some((&version, rest)) = data.split_first() else {
            return Ok(Follower::default());
        };
        match postcard::take_from_bytes(rest) {
            Ok(((active, number, state), [])) if version == VERSION => {
                let new = Follower {
                    active,
                    number,
                    state,
                };
                let is_short = new.state.len() <= Self::MOST_STATE;
                is_short.then_some(new).ok_or(Unreadable)
            }
            _ => Err(Unreadable),
        }
    }

    pub fn write(&self) -> Vec<u8> {
        let all = (self.active, self.number, &self.state);
        let mut data = Vec::from([VERSION]);
        data.extend(postcard::to_allocvec(&all).expect("it can always be written"));
        data
    }

    pub fn number(&self) -> u32 {
        self.number
    }

    pub fn state(&self) -> &[u8] {
        &self.state
    }

    /// Whom a person named. That one may have left the unit.
    pub(crate) fn active(&self) -> Option<PublicKey> {
        self.active
    }

    /// False if nothing changed.
    pub(crate) fn run_on(&mut self, active: Option<PublicKey>) -> bool {
        let is_new = self.active != active;
        if is_new {
            self.active = active;
            self.number = self.number.wrapping_add(1);
        }
        is_new
    }

    /// False if nothing changed, or if it is too long.
    pub(crate) fn keep(&mut self, state: Vec<u8>) -> bool {
        let is_new = self.state != state && state.len() <= Self::MOST_STATE;
        if is_new {
            self.state = state;
        }
        is_new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    const KITCHEN: PublicKey = PublicKey([2; 32]);

    /// Sticks and other EvolOS have it like this.
    #[test]
    fn the_bytes_stay_as_they_are() {
        let mut follower = Follower::default();
        assert_eq!(follower.write(), [1, 0, 0, 0]);
        assert!(follower.run_on(Some(KITCHEN)));
        assert!(follower.keep(b"on".into()));
        let expected = [&[1, 1][..], &[2; 32], &[1, 2], b"on"].concat();
        assert_eq!(follower.write(), expected);
        assert_eq!(Follower::read(&expected), Ok(follower));
        let names = [PartName::Automation, PartName::Computers, PartName::Desk];
        for (at, name) in names.iter().enumerate() {
            assert_eq!(postcard::to_allocvec(name).unwrap(), [at as u8]);
        }
    }

    #[test]
    fn the_longest_one_needs_one_window() {
        let longest = Follower {
            active: Some(KITCHEN),
            number: u32::MAX,
            state: vec![0xFF; Follower::MOST_STATE],
        };
        let data = longest.write();
        assert_eq!(data.len(), 44_042);
        assert!(data.len() <= Follower::MOST);
        assert_eq!(Follower::read(&data), Ok(longest));
    }

    #[test]
    fn nothing_at_all_is_a_new_one() {
        assert_eq!(Follower::read(&[]), Ok(Follower::default()));
    }

    #[test]
    fn what_it_does_not_understand_is_unreadable() {
        let fine = [&[1, 1][..], &[2; 32], &[1, 2], b"on"].concat();
        for end in 1..fine.len() {
            assert_eq!(Follower::read(&fine[..end]), Err(Unreadable), "{end}");
        }
        let mut newer = fine.clone();
        newer[0] = 2;
        assert_eq!(Follower::read(&newer), Err(Unreadable));
        assert_eq!(Follower::read(&[&fine[..], &[0]].concat()), Err(Unreadable));
        let too_long = Follower {
            state: vec![0; Follower::MOST_STATE + 1],
            ..Follower::default()
        };
        assert_eq!(Follower::read(&too_long.write()), Err(Unreadable));
        // It says that four billion bytes follow.
        let lies = [1, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 1];
        assert_eq!(Follower::read(&lies), Err(Unreadable));
    }

    #[test]
    fn only_a_change_counts() {
        let mut follower = Follower::default();
        assert!(!follower.run_on(None) && !follower.keep(Vec::new()));
        assert!(!follower.keep(vec![0; Follower::MOST_STATE + 1]));
        assert_eq!(follower, Follower::default());
        assert!(follower.keep(b"on".into()));
        assert_eq!((follower.number(), follower.state()), (0, &b"on"[..]));
        assert!(follower.run_on(Some(KITCHEN)) && !follower.run_on(Some(KITCHEN)));
        assert!(follower.run_on(None));
        assert_eq!((follower.number(), follower.state()), (2, &b"on"[..]));
    }
}
