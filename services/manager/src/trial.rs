//! A new version runs for the first time. It stays only if everything works that
//! worked before. Otherwise the PC restarts, and the version before it is back.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::CellState;

/// Without them, nobody could ask for another version.
const NEEDED: [&str; 3] = ["display", "chat", "storage"];
/// Nothing may crash for so long.
const STEADY: Duration = Duration::from_secs(30);
const LONGEST: Duration = Duration::from_secs(5 * 60);
const PAUSE: Duration = Duration::from_secs(1);

/// The manager writes such lines behind the list of a new version, one for each
/// cell that already failed in the version before it.
const WITHOUT: &str = "without ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The version stays, as soon as the stick says so.
    Works,
    Fails,
}

pub struct Trial {
    end: Duration,
    /// Cells that may fail. None of [`NEEDED`], even if it failed before.
    without: Vec<String>,
    steady_since: Option<Duration>,
}

impl Trial {
    pub fn new(list: &str, now: Duration) -> Trial {
        let without = list.lines().filter_map(|line| line.strip_prefix(WITHOUT));
        let without = without.filter(|name| !NEEDED.contains(name));
        Trial {
            end: now + LONGEST,
            without: without.map(String::from).collect(),
            steady_since: None,
        }
    }

    /// All cells that run in every PC, by their names.
    pub fn look<'a>(
        &mut self,
        cells: impl Iterator<Item = (&'a str, CellState)>,
        now: Duration,
    ) -> Option<Verdict> {
        let mut works = true;
        for (name, state) in cells {
            let may_fail = self.without.iter().any(|without| without == name);
            works &= match state {
                CellState::Running => true,
                CellState::NotNeeded | CellState::NotInstalled => !NEEDED.contains(&name),
                CellState::Failed if !may_fail => return Some(Verdict::Fails),
                CellState::Restarting | CellState::Failed => may_fail,
            };
        }
        if !works {
            self.steady_since = None;
        } else if now >= *self.steady_since.get_or_insert(now) + STEADY {
            return Some(Verdict::Works);
        }
        (now >= self.end).then_some(Verdict::Fails)
    }

    /// The stick does not say yet that the version works.
    pub fn try_again(&mut self, now: Duration) {
        self.steady_since = Some((now + PAUSE).saturating_sub(STEADY));
    }

    pub fn due(&self) -> Duration {
        let steady = self.steady_since.map(|since| since + STEADY);
        steady.map_or(self.end, |steady| steady.min(self.end))
    }
}

/// What the head of a new version says about the cells that fail now.
pub fn with_failures<'a>(list: &str, failed: impl Iterator<Item = &'a str>) -> String {
    let mut text = String::from(list);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    for name in failed {
        text.extend([WITHOUT, name, "\n"]);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use CellState::{Failed, NotNeeded, Restarting, Running};

    const GOOD: [(&str, CellState); 4] = [
        ("display", Running),
        ("chat", Running),
        ("storage", Running),
        ("usb", NotNeeded),
    ];

    fn with(name: &'static str, state: CellState) -> Vec<(&'static str, CellState)> {
        let mut cells = Vec::from(GOOD);
        cells.retain(|(other, _)| *other != name);
        cells.push((name, state));
        cells
    }

    fn look(trial: &mut Trial, cells: &[(&str, CellState)], second: u64) -> Option<Verdict> {
        trial.look(cells.iter().copied(), Duration::from_secs(second))
    }

    #[test]
    fn a_version_that_runs_for_a_while_stays() {
        let mut trial = Trial::new("", Duration::ZERO);
        assert_eq!(look(&mut trial, &GOOD, 2), None);
        assert_eq!(trial.due(), Duration::from_secs(32));
        assert_eq!(look(&mut trial, &GOOD, 31), None);
        assert_eq!(look(&mut trial, &GOOD, 32), Some(Verdict::Works));
        trial.try_again(Duration::from_secs(32));
        assert_eq!(look(&mut trial, &GOOD, 32), None);
        assert_eq!(trial.due(), Duration::from_secs(33));
        assert_eq!(look(&mut trial, &GOOD, 33), Some(Verdict::Works));
    }

    /// Nobody installed it here, so it says nothing about the version. Installed in the
    /// middle of the trial, it has to work like the others.
    #[test]
    fn a_part_that_is_not_installed_is_no_fault() {
        let mut trial = Trial::new("", Duration::ZERO);
        let without = with("player", CellState::NotInstalled);
        assert_eq!(look(&mut trial, &without, 0), None);
        assert_eq!(look(&mut trial, &without, 30), Some(Verdict::Works));

        let mut trial = Trial::new("", Duration::ZERO);
        look(&mut trial, &without, 0);
        look(&mut trial, &with("player", Restarting), 20);
        look(&mut trial, &with("player", Running), 21);
        assert_eq!(look(&mut trial, &with("player", Running), 30), None);
        assert_eq!(look(&mut trial, &without, 31), None, "removed again");
        let verdict = look(&mut trial, &with("player", Failed), 40);
        assert_eq!(verdict, Some(Verdict::Fails));

        for name in NEEDED {
            let mut trial = Trial::new("", Duration::ZERO);
            let cells = with(name, CellState::NotInstalled);
            look(&mut trial, &cells, 0);
            assert_eq!(look(&mut trial, &cells, 40), None, "{name}");
        }
    }

    #[test]
    fn a_crash_starts_the_wait_again() {
        let mut trial = Trial::new("", Duration::ZERO);
        look(&mut trial, &GOOD, 0);
        look(&mut trial, &with("clock", Restarting), 29);
        assert_eq!(look(&mut trial, &GOOD, 30), None);
        assert_eq!(look(&mut trial, &GOOD, 59), None);
        assert_eq!(look(&mut trial, &GOOD, 60), Some(Verdict::Works));
    }

    #[test]
    fn a_version_that_lost_something_goes() {
        let mut trial = Trial::new("", Duration::ZERO);
        let verdict = look(&mut trial, &with("clock", Failed), 0);
        assert_eq!(verdict, Some(Verdict::Fails));
        for cells in [
            with("clock", Restarting),
            with("chat", NotNeeded),
            with("storage", NotNeeded),
        ] {
            let mut trial = Trial::new("", Duration::ZERO);
            assert_eq!(look(&mut trial, &cells, 299), None);
            assert_eq!(trial.due(), Duration::from_secs(300));
            assert_eq!(look(&mut trial, &cells, 300), Some(Verdict::Fails));
        }
    }

    #[test]
    fn what_failed_before_may_fail_again() {
        let text = with_failures("EvolOS list 1", ["driver 1", "clock"].into_iter());
        assert_eq!(text, "EvolOS list 1\nwithout driver 1\nwithout clock\n");
        let mut trial = Trial::new(&text, Duration::ZERO);
        let cells = with("clock", Failed);
        look(&mut trial, &cells, 0);
        assert_eq!(look(&mut trial, &cells, 30), Some(Verdict::Works));
        let mut trial = Trial::new(&text, Duration::ZERO);
        let verdict = look(&mut trial, &with("network", Failed), 0);
        assert_eq!(verdict, Some(Verdict::Fails));
    }

    /// A chat that was given up in the old version is no reason to keep a new one
    /// that nobody can use.
    #[test]
    fn what_everybody_needs_may_never_fail() {
        for name in NEEDED {
            let text = with_failures("EvolOS list 1", [name].into_iter());
            let mut trial = Trial::new(&text, Duration::ZERO);
            assert_eq!(look(&mut trial, &with(name, Restarting), 0), None);
            assert_eq!(look(&mut trial, &with(name, Restarting), 40), None);
            let verdict = look(&mut trial, &with(name, Failed), 41);
            assert_eq!(verdict, Some(Verdict::Fails), "{name}");
        }
    }
}
