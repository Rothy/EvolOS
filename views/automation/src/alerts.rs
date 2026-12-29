//! What a person has to hear of by itself, wherever they are in EvolOS. One cause
//! makes one alert, and it ends by itself, see docs/adr/0052-automation.md

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{Sensor, Use, Watched};

use crate::{
    cards::name,
    net::Step,
    state::{Action, Automation},
    words::long_ago,
};

/// A router that starts again is no reason. Without any device for so long,
/// nothing is watched any more.
const AWAY: Duration = Duration::from_secs(30 * 60);
/// A freezer needs some hours until it is cold. After this time, a person has to know
/// that nothing is watched yet.
pub(crate) const SETTLES: Duration = Duration::from_secs(12 * 60 * 60);
/// Whoever has seen an alert hears of it again after this time, if it is still true.
const AGAIN: Duration = Duration::from_secs(24 * 60 * 60);
/// Or if the value got worse by so much, in thousandths of a degree.
const WORSE: i32 = 5_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub text: String,
}

/// The causes that can be seen on their own, the most urgent one first. A number is
/// that of a sensor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Cause {
    /// It measures something that is wrong.
    Value(u32),
    /// No device is reached.
    Away,
    Silent(u32),
    /// It was wrong while nobody looked.
    Over(u32),
    /// It is not watched yet, and has not been for long.
    Unsettled(u32),
    Unproven(u32),
    Gone(u32),
}

pub(crate) struct Seen {
    cause: Cause,
    at: Duration,
    value: Option<i32>,
}

/// Food that thawed and froze again looks as before, so a person has to know.
pub(crate) struct Over {
    number: u32,
    since: Duration,
    until: Duration,
}

impl Automation {
    /// The most urgent one that nobody has seen yet.
    pub fn alert(&self) -> Option<Alert> {
        let causes = self.unseen();
        match *causes.first()? {
            Cause::Away => Some(Alert {
                title: "EvolOS does not reach your devices".into(),
                text:
                    "Nothing is watched until it does. Is there a power cut, or is the Wi-Fi off?"
                        .into(),
            }),
            Cause::Silent(_) if causes.len() > 1 => Some(Alert {
                title: format!("{} sensors send no new values", causes.len()),
                text: "Do they have power, and does the Wi-Fi reach them?".into(),
            }),
            Cause::Over(number) => self.over(number),
            Cause::Value(number)
            | Cause::Silent(number)
            | Cause::Unsettled(number)
            | Cause::Unproven(number)
            | Cause::Gone(number) => {
                let sensor = self.sensors.get(number)?;
                let (_, title, text) = self.watched(sensor)?;
                let from = &sensor.from;
                let title = match causes[0] {
                    Cause::Value(_) => format!("{title}: {from}"),
                    _ => format!("{title}: {} ({from})", name(sensor.what_for?)),
                };
                Some(Alert { title, text })
            }
        }
    }

    fn over(&self, number: u32) -> Option<Alert> {
        let over = self.over.iter().find(|over| over.number == number)?;
        let sensor = self.sensors.get(number)?;
        let long = long_ago(over.since, over.until).unwrap_or_else(|| "a moment".into());
        let ago = long_ago(over.until, self.now);
        let title = match sensor.what_for? {
            Use::Freezer => format!("The freezer was too warm: {}", sensor.from),
            _ => format!("The fridge was too warm: {}", sensor.from),
        };
        let text = match ago {
            Some(ago) => format!(
                "It lasted {long} and ended {ago} ago. All is well again, but look at the food."
            ),
            None => format!("It lasted {long}. All is well again, but look at the food."),
        };
        Some(Alert { title, text })
    }

    /// The person has seen what [`Automation::alert`] says. It comes back if its
    /// reason was gone meanwhile, if it gets worse, or if it lasts.
    pub fn see_alert(&mut self) {
        for cause in self.unseen() {
            if let Cause::Over(number) = cause {
                self.over.retain(|over| over.number != number);
                continue;
            }
            self.seen.retain(|seen| seen.cause != cause);
            let (at, value) = (self.now, self.value(cause));
            self.seen.push(Seen { cause, at, value });
        }
    }

    /// Whether time alone can bring an alert, now or later.
    pub fn may_alert(&self) -> bool {
        let mut watched = self.sensors.watched();
        watched.any(|(_, sensor)| sensor.watched != Watched::Well)
    }

    /// All of the most urgent kind. Only silent sensors come together.
    fn unseen(&self) -> Vec<Cause> {
        let mut causes = self.causes();
        causes.retain(|cause| !self.has_seen(*cause));
        causes.sort();
        let is_one = !matches!(causes.first(), Some(Cause::Silent(_)));
        if is_one {
            causes.truncate(1);
        }
        causes.retain(|cause| is_one || matches!(cause, Cause::Silent(_)));
        causes
    }

    fn has_seen(&self, cause: Cause) -> bool {
        let Some(seen) = self.seen.iter().find(|seen| seen.cause == cause) else {
            return false;
        };
        let has_time = matches!(cause, Cause::Value(_) | Cause::Silent(_) | Cause::Away);
        let is_long_ago = has_time && self.now.saturating_sub(seen.at) >= AGAIN;
        let is_worse = match (cause, seen.value, self.value(cause)) {
            (Cause::Value(_), Some(then), Some(now)) => now.saturating_sub(then) >= WORSE,
            _ => false,
        };
        !is_long_ago && !is_worse
    }

    /// How far beyond its limit it is.
    fn value(&self, cause: Cause) -> Option<i32> {
        let Cause::Value(number) = cause else {
            return None;
        };
        let sensor = self.sensors.get(number)?;
        let (limit, value) = (sensor.limit?, sensor.thousandths?);
        Some(match limit.side {
            evolos_protocol::Side::Above => value.saturating_sub(limit.at),
            evolos_protocol::Side::Below => limit.at.saturating_sub(value),
        })
    }

    fn causes(&self) -> Vec<Cause> {
        let mut causes: Vec<Cause> = Vec::new();
        for (number, sensor) in self.sensors.watched() {
            let is_long = |since, time| self.now.saturating_sub(since) >= time;
            let cause = match sensor.watched {
                Watched::Alert { .. } => Cause::Value(number),
                Watched::Silent { .. } => Cause::Silent(number),
                Watched::Unproven => Cause::Unproven(number),
                Watched::Gone => Cause::Gone(number),
                Watched::Away { since } if is_long(since, AWAY) => Cause::Away,
                Watched::Settling { since } if is_long(since, SETTLES) => Cause::Unsettled(number),
                _ => continue,
            };
            if cause != Cause::Away || !causes.contains(&cause) {
                causes.push(cause);
            }
        }
        causes.extend(self.over.iter().map(|over| Cause::Over(over.number)));
        causes
    }

    /// Before the news about it are taken.
    pub(crate) fn follow_alert(&mut self, new: &Sensor) {
        let Some((number, old)) = self.sensors.find(&new.id) else {
            return;
        };
        let is_food = matches!(new.what_for, Some(Use::Freezer | Use::Fridge));
        let is_same = is_food && old.what_for == new.what_for && !new.is_quiet;
        match (old.watched, new.watched) {
            (Watched::Alert { since }, Watched::Well | Watched::Beyond { .. })
                if is_same && !self.has_seen(Cause::Value(number)) =>
            {
                let until = self.now;
                self.over.push(Over {
                    number,
                    since,
                    until,
                });
            }
            (_, Watched::Alert { .. }) => self.over.retain(|over| over.number != number),
            _ => {}
        }
    }

    /// What was seen and is over can come again as something new.
    pub(crate) fn forget_seen(&mut self) {
        let causes = self.causes();
        self.seen.retain(|seen| causes.contains(&seen.cause));
        let sensors = &self.sensors;
        self.over.retain(|over| sensors.get(over.number).is_some());
    }

    /// Brings the cards that need a person to the top of the screen.
    pub fn show_alerts(&mut self) {
        if self.is_net_shown() {
            self.act(Action::Net(Step::ToList));
        }
        self.clear_search();
        self.sensors.leave();
    }
}
