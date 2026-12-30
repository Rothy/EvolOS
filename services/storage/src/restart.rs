//! Keeps the password of a Wi-Fi for one start, so that a PC comes back into it after a
//! restart that was ordered from far away. The start that finds it uses it up: its place
//! on the disk is overwritten first, and without that nobody gets it. Only a new version
//! on its first start leaves it for the version before, until it is clear which of the
//! two stays.
//! docs/adr/0073-operate-another-evolos.md

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{KeyFileEvent, WifiLogin};
use evolos_saved::{FOLDER, Id, RESTART, Record};

use crate::{
    Attempt, Watched,
    fat::{Disk, Place, find},
    file::Copies,
};

/// Begins the content. Whoever does not know this form overwrites it unread.
const FORM: u8 = 1;

#[derive(Default)]
pub struct Restart {
    /// The file on this disk, once both copies were seen.
    file: Option<Found>,
    /// Set while there is something to do on the disk.
    attempt: Option<Attempt>,
    /// A password from before this start may still be on the disk.
    is_used: bool,
    /// The version before may need it once more.
    is_on_trial: bool,
    /// For the next start. `Some(None)` if it needs nothing.
    wanted: Option<Option<WifiLogin>>,
    /// The next start finds it, so this one must not take it for its own.
    is_over: bool,
    /// The manager waits for this.
    is_answered: bool,
    /// For each cell with the keys until the PC is off.
    login: Option<WifiLogin>,
    must_tell: bool,
}

struct Found {
    place: Place,
    /// Of the newest copy.
    counter: u64,
    half: usize,
}

impl Restart {
    pub fn trial(&mut self, is_on_trial: bool) {
        self.is_on_trial = is_on_trial;
        if !is_on_trial && self.is_used {
            self.attempt.get_or_insert_default().due = Duration::ZERO;
        }
    }

    pub fn stick_is_new(&mut self) {
        self.file = None;
        self.attempt = (!self.is_over).then(Attempt::default);
    }

    pub fn stick_gone(&mut self) {
        self.file = None;
        self.attempt = None;
    }

    /// Nothing can be kept without one, and the restart does not wait for it.
    pub fn no_stick(&mut self) {
        self.is_answered |= self.wanted.take().is_some();
    }

    /// Whether the next start would find a password here.
    pub fn can_keep(&self) -> bool {
        self.file.is_some() && !self.attempt.is_some_and(Attempt::is_slow)
    }

    /// The PC restarts right after the answer.
    pub fn keep(&mut self, login: Option<WifiLogin>) {
        self.wanted = Some(login.filter(WifiLogin::is_possible));
        self.attempt = Some(Attempt::default());
    }

    /// Whether everything is done that [`Restart::keep`] asked for.
    pub fn take_answer(&mut self) -> bool {
        core::mem::take(&mut self.is_answered)
    }

    /// A new cell with the keys knows nothing.
    pub fn keys_connected(&mut self) {
        self.must_tell = self.login.is_some();
    }

    /// Nothing while the password is still on the disk, because each later start would
    /// find it as well.
    pub fn take_event(&mut self) -> Option<KeyFileEvent> {
        let is_for_one_start = !self.is_used || self.is_on_trial;
        let login = self.login.as_ref().filter(|_| is_for_one_start);
        let login = login.filter(|_| core::mem::take(&mut self.must_tell))?;
        Some(KeyFileEvent::AfterRestart(login.clone()))
    }

    pub fn due(&self) -> Option<Duration> {
        self.attempt.map(|attempt| attempt.due)
    }

    /// Returns a line for the log.
    pub fn work(
        &mut self,
        disk: impl Disk,
        start: u64,
        id: &Id,
        now: Duration,
    ) -> Option<&'static str> {
        let attempt = self.attempt.take_if(|attempt| attempt.due <= now)?;
        let mut disk = Watched {
            disk,
            has_failed: false,
        };
        let mut line = None;
        if self.file.is_none() && !self.is_over {
            line = self.look(&mut disk, start, id);
        }
        let is_done = !disk.has_failed && self.write(&mut disk, id).is_some();
        if is_done || self.file.is_none() && !disk.has_failed {
            let wanted = self.wanted.take();
            self.is_answered |= wanted.is_some();
            let is_kept = is_done && wanted.flatten().is_some();
            return line.or(is_kept.then_some("kept the Wi-Fi for the next start"));
        }
        let next = attempt.next_or_slow(now);
        if next.is_slow() {
            // The restart does not wait any longer.
            self.is_answered |= self.wanted.take().is_some();
        }
        self.attempt = Some(next);
        let is_first = !attempt.is_slow();
        let failure = is_first.then_some("the stick does not take what a restart needs");
        failure.or(line)
    }

    /// Reads what the last start left. Whoever gets it uses it, connected or not.
    fn look(&mut self, disk: &mut Watched<impl Disk>, start: u64, id: &Id) -> Option<&'static str> {
        let place = find(disk, start, &["EVOLOS", FOLDER], RESTART.name)?;
        if place.bytes as usize != RESTART.bytes() {
            return None;
        }
        let copies = Copies::from(RESTART);
        let newest = copies.newest(disk, &place, |copy| copy.id == *id);
        let (half, newest) = newest.filter(|_| !disk.has_failed)?;
        for half in [0, 1] {
            // Also what was not written to the end can hold a part of it.
            let block = disk.read(place.block(copies.first[half])?)?;
            self.is_used |= !is_empty(&block, id);
        }
        self.file = Some(Found {
            place,
            counter: newest.counter,
            half,
        });
        let login = read(&newest.content)?;
        self.login = Some(login);
        self.must_tell = true;
        Some("found a Wi-Fi for this start")
    }

    /// Overwrites what was used and writes what the next start needs.
    fn write(&mut self, disk: &mut impl Disk, id: &Id) -> Option<()> {
        if self.is_used && !self.is_on_trial {
            // The newest one first, so that nothing old can count again.
            let newest = self.file.as_ref()?.half;
            self.copy(disk, id, newest, Vec::new())?;
            self.copy(disk, id, 1 - newest, Vec::new())?;
            self.is_used = false;
        }
        if let Some(Some(login)) = &self.wanted {
            let content = write(login);
            let older = 1 - self.file.as_ref()?.half;
            self.is_over = true;
            self.copy(disk, id, older, content)?;
            // The next start overwrites both copies. Now this one would lose the new one.
            self.is_used = false;
        }
        Some(())
    }

    /// Checks the result.
    fn copy(&mut self, disk: &mut impl Disk, id: &Id, half: usize, content: Vec<u8>) -> Option<()> {
        let file = self.file.as_mut()?;
        let record = Record {
            id: *id,
            counter: file.counter.checked_add(1)?,
            content,
        };
        Copies::from(RESTART).write(disk, &file.place, half, &record)?;
        (file.counter, file.half) = (record.counter, half);
        Some(())
    }
}

/// Whether nothing of a password is in this copy, not even one that was cut off.
fn is_empty(block: &[u8], id: &Id) -> bool {
    let is_new = block.iter().all(|byte| *byte == 0);
    let record = Record::read(block, RESTART.most);
    let record = record.filter(|record| record.id == *id && record.content.is_empty());
    is_new
        || record
            .and_then(|record| record.write(RESTART.most))
            .as_deref()
            == Some(block)
}

fn write(login: &WifiLogin) -> Vec<u8> {
    let name = login.name.as_bytes();
    let head = [FORM, name.len() as u8];
    [&head, name, login.password.as_bytes()].concat()
}

fn read(content: &[u8]) -> Option<WifiLogin> {
    let [FORM, length, rest @ ..] = content else {
        return None;
    };
    let (name, password) = rest.split_at_checked(usize::from(*length))?;
    let text = |bytes: &[u8]| core::str::from_utf8(bytes).ok().map(String::from);
    let login = WifiLogin {
        name: text(name)?,
        password: text(password)?,
    };
    login.is_possible().then_some(login)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        TRIES,
        fat::tests::{START, Stick},
        file::{self, tests::ID},
    };
    use alloc::vec;
    use evolos_protocol::{MAX_NETWORK_NAME, MAX_WIFI_PASSWORD};

    const NOW: Duration = Duration::ZERO;
    const SECRET: &str = "made-up password";

    /// As the boot part creates the file.
    pub fn with_file(mut stick: Stick) -> Stick {
        let record = Record {
            id: ID,
            counter: 1,
            content: vec![],
        };
        let mut data = record.write(RESTART.most).unwrap();
        data.resize(RESTART.bytes(), 0);
        stick.add_file(b"RESTART DAT", 15_000, &data);
        stick.writes = 0;
        stick
    }

    fn new_stick() -> Stick {
        with_file(file::tests::new_stick())
    }

    pub fn home() -> WifiLogin {
        WifiLogin {
            name: "Home".into(),
            password: SECRET.into(),
        }
    }

    /// Whether it is anywhere on the disk.
    pub fn is_on(stick: &Stick) -> bool {
        let secret = SECRET.as_bytes();
        let mut blocks = stick.blocks.values();
        blocks.any(|block| block.windows(secret.len()).any(|part| part == secret))
    }

    /// Until nothing is due, or for as long as a manager waits.
    fn work(restart: &mut Restart, stick: &mut Stick) {
        for _ in 0..TRIES {
            let Some(due) = restart.due() else {
                break;
            };
            restart.work(&mut *stick, START, &ID, due);
        }
    }

    fn started(stick: &mut Stick, is_on_trial: bool) -> Restart {
        let mut restart = Restart::default();
        if is_on_trial {
            restart.trial(true);
        }
        restart.keys_connected();
        restart.stick_is_new();
        assert!(!restart.can_keep(), "nobody has looked yet");
        work(&mut restart, stick);
        restart
    }

    fn found(restart: &mut Restart) -> Option<WifiLogin> {
        match restart.take_event()? {
            KeyFileEvent::AfterRestart(login) => Some(login),
            _ => panic!("another event"),
        }
    }

    fn keep(restart: &mut Restart, stick: &mut Stick) {
        restart.keep(Some(home()));
        assert!(!restart.take_answer(), "not yet");
        work(restart, stick);
        assert!(restart.take_answer() && !restart.take_answer());
    }

    #[test]
    fn exactly_the_next_start_finds_it_and_overwrites_it() {
        let mut stick = new_stick();
        for _ in 0..3 {
            let mut restart = started(&mut stick, false);
            assert_eq!(found(&mut restart), None);
            assert!(restart.can_keep());
            let before = stick.writes;
            keep(&mut restart, &mut stick);
            assert_eq!(stick.writes, before + 1);
            assert!(is_on(&stick));

            let mut restart = started(&mut stick, false);
            assert!(!is_on(&stick), "before anybody has used it");
            assert_eq!(found(&mut restart), Some(home()));
            assert_eq!(found(&mut restart), None, "once for each cell");
            restart.keys_connected();
            assert_eq!(found(&mut restart), Some(home()), "until the PC is off");
        }
    }

    #[test]
    fn a_start_without_one_writes_nothing() {
        let mut stick = new_stick();
        for _ in 0..3 {
            let mut restart = started(&mut stick, false);
            assert_eq!((restart.due(), found(&mut restart)), (None, None));
        }
        assert_eq!(stick.writes, 0);
        let mut restart = started(&mut stick, false);
        for nothing in [
            None,
            Some(WifiLogin {
                password: "x".repeat(MAX_WIFI_PASSWORD + 1),
                ..home()
            }),
        ] {
            restart.keep(nothing);
            work(&mut restart, &mut stick);
            assert!(restart.take_answer());
        }
        assert_eq!(stick.writes, 0);
    }

    #[test]
    fn the_longest_one_survives_the_way() {
        let longest = WifiLogin {
            name: "n".repeat(MAX_NETWORK_NAME),
            password: "p".repeat(MAX_WIFI_PASSWORD),
        };
        assert!(write(&longest).len() <= RESTART.most);
        for login in [longest, home()] {
            assert_eq!(read(&write(&login)), Some(login));
        }
        for bad in [
            &[][..],
            &[2, 1, b'a', b'b'],
            &[FORM, 9, b'a'],
            &[FORM, 1, b'a'],
        ] {
            assert_eq!(read(bad), None);
        }
    }

    /// The version before starts again if the new one does not work, or if the power goes
    /// while nobody knows that yet.
    #[test]
    fn a_new_version_leaves_it_until_it_stays() {
        let mut stick = new_stick();
        keep(&mut started(&mut stick, false), &mut stick);
        for _ in 0..2 {
            // The storage can crash there as well.
            let mut restart = started(&mut stick, true);
            assert_eq!(found(&mut restart), Some(home()));
            assert!(is_on(&stick) && restart.can_keep());
        }
        let mut works = stick.clone();
        let mut restart = started(&mut works, true);
        restart.trial(false);
        work(&mut restart, &mut works);
        assert!(!is_on(&works));

        let mut before = started(&mut stick, false);
        assert_eq!(found(&mut before), Some(home()));
        assert!(!is_on(&stick));
        assert_eq!(found(&mut started(&mut stick, false)), None);
    }

    /// A restart from far away can be ordered in the first seconds of a new version.
    #[test]
    fn a_new_version_can_write_another_one() {
        let mut stick = new_stick();
        keep(&mut started(&mut stick, false), &mut stick);
        let mut restart = started(&mut stick, true);
        let other = WifiLogin {
            password: "another one".into(),
            ..home()
        };
        restart.keep(Some(other.clone()));
        work(&mut restart, &mut stick);
        assert!(restart.take_answer());
        // Just now, the version turns out to work.
        restart.trial(false);
        work(&mut restart, &mut stick);
        assert_eq!(found(&mut started(&mut stick, false)), Some(other));
        assert!(!is_on(&stick));
    }

    #[test]
    fn a_power_cut_while_it_is_written_leaves_all_or_nothing() {
        for writes in 0..2 {
            let mut stick = new_stick();
            let mut restart = started(&mut stick, false);
            stick.writes_left = Some(writes);
            restart.keep(Some(home()));
            work(&mut restart, &mut stick);
            stick.writes_left = None;
            let login = found(&mut started(&mut stick, false));
            assert_eq!(login, (writes > 0).then(home));
            assert!(!is_on(&stick));
        }
    }

    /// Otherwise each start would get it, also after a power cut.
    #[test]
    fn a_stick_that_cannot_be_overwritten_gives_nothing_away() {
        for writes in 0..2 {
            let mut stick = new_stick();
            keep(&mut started(&mut stick, false), &mut stick);
            for _ in 0..3 {
                stick.writes_left = Some(writes);
                assert_eq!(found(&mut started(&mut stick, false)), None);
            }
        }
        let mut stick = new_stick();
        keep(&mut started(&mut stick, false), &mut stick);
        let mut restart = Restart::default();
        restart.stick_is_new();
        stick.writes_left = Some(0);
        let line = restart.work(&mut stick, START, &ID, NOW);
        assert_eq!(line, Some("the stick does not take what a restart needs"));
        assert_eq!(found(&mut restart), None);
        // The next try works.
        stick.writes_left = None;
        work(&mut restart, &mut stick);
        assert_eq!(found(&mut restart), Some(home()));
        assert!(!is_on(&stick));
    }

    #[test]
    fn a_power_cut_while_it_is_overwritten_leaves_it_for_no_longer_than_one_start() {
        for writes in 0..2 {
            let mut stick = new_stick();
            keep(&mut started(&mut stick, false), &mut stick);
            stick.writes_left = Some(writes);
            assert_eq!(found(&mut started(&mut stick, false)), None, "not yet");
            stick.writes_left = None;
            let login = found(&mut started(&mut stick, false));
            assert_eq!(login, (writes == 0).then(home));
            assert!(!is_on(&stick), "after {writes}");
        }
    }

    /// One block, of which only the first half got to the stick.
    #[test]
    fn half_of_one_is_overwritten_too() {
        let mut stick = new_stick();
        keep(&mut started(&mut stick, false), &mut stick);
        let block = stick.blocks.values_mut().find(|block| {
            let secret = SECRET.as_bytes();
            block.windows(secret.len()).any(|part| part == secret)
        });
        block.unwrap()[300] = 1;
        let mut restart = started(&mut stick, false);
        assert_eq!(
            found(&mut restart),
            Some(home()),
            "behind the end, it says nothing"
        );
        assert!(!is_on(&stick));

        keep(&mut started(&mut stick, false), &mut stick);
        let block = stick.blocks.values_mut().find(|block| {
            let secret = SECRET.as_bytes();
            block.windows(secret.len()).any(|part| part == secret)
        });
        block.unwrap()[45] ^= 1;
        let mut restart = started(&mut stick, false);
        assert_eq!(found(&mut restart), None, "its checksum is wrong");
        assert!(!is_on(&stick));
    }

    /// The restart happens as before, and the manager has its answer in time.
    #[test]
    fn a_stick_that_takes_nothing_holds_nobody_up() {
        let mut stick = new_stick();
        let mut restart = started(&mut stick, false);
        stick.writes_left = Some(0);
        restart.keep(Some(home()));
        work(&mut restart, &mut stick);
        assert!(restart.take_answer() && !restart.can_keep());

        let mut old = file::tests::new_stick();
        let mut restart = started(&mut old, false);
        assert!(!restart.can_keep(), "it has no such file");
        restart.keep(Some(home()));
        work(&mut restart, &mut old);
        assert!(restart.take_answer() && !is_on(&old));

        restart.stick_gone();
        restart.keep(Some(home()));
        restart.no_stick();
        assert!(restart.take_answer());
    }

    #[test]
    fn a_stick_that_comes_back_before_the_restart_keeps_it() {
        let mut stick = new_stick();
        let mut restart = started(&mut stick, false);
        keep(&mut restart, &mut stick);
        restart.stick_gone();
        restart.stick_is_new();
        work(&mut restart, &mut stick);
        assert_eq!(found(&mut restart), None);
        assert!(is_on(&stick), "this start has nothing to use up");
        let copy = &mut stick.clone();
        assert_eq!(found(&mut started(copy, false)), Some(home()));
    }

    #[test]
    fn a_stick_that_cannot_be_read_gets_another_try() {
        let mut stick = new_stick();
        keep(&mut started(&mut stick, false), &mut stick);
        for reads in 0..12 {
            let mut stick = stick.clone();
            stick.fails_after = Some(reads);
            let mut restart = Restart::default();
            restart.stick_is_new();
            restart.work(&mut stick, START, &ID, NOW);
            stick.fails_after = None;
            work(&mut restart, &mut stick);
            assert_eq!(found(&mut restart), Some(home()), "after {reads}");
            assert!(!is_on(&stick));
        }
    }
}
