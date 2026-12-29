//! What a person has to hear of by itself, wherever they are in EvolOS. One cause
//! makes one alert, and it ends by itself, see docs/adr/0052-automation.md

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{Sensor, Watched};

use crate::{
    cards::{called, reason},
    state::Automation,
    words::long_ago,
};

/// A router that starts again is no reason. Without any device for so long,
/// nothing is watched any more.
const AWAY: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub text: String,
}

/// The causes that can be seen on their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    /// This sensor measures something that is wrong.
    Value(u32),
    /// This sensor is silent.
    Silent(u32),
    /// No device is reached.
    Away,
}

impl Automation {
    /// The most urgent one that nobody has seen yet.
    pub fn alert(&self) -> Option<Alert> {
        let causes = self.unseen();
        match causes.first()? {
            Cause::Value(number) => {
                let sensor = self.sensors.get(*number)?;
                let (title, todo) = reason(sensor.what_for?);
                Some(Alert {
                    title: format!("{title}: {}", sensor.from),
                    text: self.since(sensor, todo),
                })
            }
            Cause::Silent(number) if causes.len() == 1 => {
                let sensor = self.sensors.get(*number)?;
                let text = "Has the sensor power, and does the Wi-Fi reach it?";
                Some(Alert {
                    title: format!("No new values: {}", called(sensor)),
                    text: self.since(sensor, text),
                })
            }
            Cause::Silent(_) => Some(Alert {
                title: format!("{} sensors send no new values", causes.len()),
                text: "Do they have power, and does the Wi-Fi reach them?".into(),
            }),
            Cause::Away => Some(Alert {
                title: "EvolOS does not reach your devices".into(),
                text: "Nothing is watched until it does. Is the Wi-Fi on?".into(),
            }),
        }
    }

    /// The person has seen what [`Automation::alert`] says. It comes back only if
    /// its reason was gone meanwhile.
    pub fn see_alert(&mut self) {
        let causes = self.unseen();
        self.seen.extend(causes);
    }

    /// All of the most urgent kind. Those with a wrong value one after the other.
    fn unseen(&self) -> Vec<Cause> {
        let mut causes = self.causes();
        causes.retain(|cause| !self.seen.contains(cause));
        if let Some(value) = causes.iter().find(|one| matches!(one, Cause::Value(_))) {
            return Vec::from([*value]);
        }
        if causes.contains(&Cause::Away) {
            return Vec::from([Cause::Away]);
        }
        causes
    }

    fn causes(&self) -> Vec<Cause> {
        let mut causes = Vec::new();
        for (number, sensor) in self.sensors.watched() {
            let cause = match sensor.watched {
                Watched::Alert { .. } => Cause::Value(number),
                Watched::Silent { .. } => Cause::Silent(number),
                Watched::Away { since } if self.now.saturating_sub(since) >= AWAY => Cause::Away,
                _ => continue,
            };
            if !causes.contains(&cause) {
                causes.push(cause);
            }
        }
        causes
    }

    /// What was seen and is over can come again as something new.
    pub(crate) fn forget_seen(&mut self) {
        let causes = self.causes();
        self.seen.retain(|cause| causes.contains(cause));
    }

    fn since(&self, sensor: &Sensor, text: &str) -> String {
        let since = match sensor.watched {
            Watched::Alert { since } | Watched::Silent { since } => since,
            _ => return text.into(),
        };
        match long_ago(since, self.now) {
            Some(time) => format!("Since {time}. {text}"),
            None => text.into(),
        }
    }
}
