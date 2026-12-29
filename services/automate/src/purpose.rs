//! What a sensor is for, and what follows from that. A person only chooses the
//! purpose, the numbers come with it. See docs/adr/0052-automation.md

use core::{ops::RangeInclusive, time::Duration};
use evolos_protocol::ThingId;
use serde::{Deserialize, Serialize};

const MINUTE: u32 = 60;
/// In a large home, a value comes only every four to five minutes, because the
/// devices take turns.
const SILENCE: RangeInclusive<u32> = 10 * MINUTE..=24 * 60 * MINUTE;
const LASTS: RangeInclusive<u32> = MINUTE..=24 * 60 * MINUTE;
/// What sensors for a home can measure, in thousandths of a degree.
const DEGREES: RangeInclusive<i32> = -100_000..=150_000;

/// The answers to "What is this for?" about a temperature. Part of what is saved,
/// so new ones stand at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Use {
    Freezer,
    Fridge,
    Room,
    Outside,
}

/// One automation. It lives and dies as a whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Purpose {
    pub sensor: ThingId,
    pub what_for: Use,
    /// `None` if the value is only shown.
    pub limit: Option<Limit>,
    /// Seconds without a new value after which it does not work any more.
    pub silence: u32,
}

/// When a value is a reason to speak up. All values are thousandths of the unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    pub side: Side,
    /// Beyond this value, something is wrong.
    pub at: i32,
    /// From here on, all is well again. Apart from `at`, so that a value that
    /// trembles around the limit does not speak up again and again.
    pub well: i32,
    /// Seconds beyond the limit until somebody hears of it.
    pub lasts: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Above,
    Below,
}

/// Why something is no automation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// No sensor measures this.
    Value,
    /// It could begin and end at the same value, or never end.
    Order,
    /// Too short or too long.
    Time,
}

impl Purpose {
    /// The recipe for this answer.
    pub fn new(sensor: ThingId, what_for: Use) -> Self {
        let limit = |side, at, well, minutes| Limit {
            side,
            at,
            well,
            lasts: minutes * MINUTE,
        };
        let limit = match what_for {
            Use::Freezer => Some(limit(Side::Above, -12_000, -14_000, 20)),
            Use::Fridge => Some(limit(Side::Above, 10_000, 8_000, 30)),
            // Pipes freeze soon after that.
            Use::Room => Some(limit(Side::Below, 5_000, 7_000, 20)),
            Use::Outside => None,
        };
        Purpose {
            sensor,
            what_for,
            limit,
            silence: 30 * MINUTE,
        }
    }

    /// Everything that was saved, or that a model made, has to pass this first.
    pub fn check(&self) -> Result<(), Fault> {
        if !SILENCE.contains(&self.silence) {
            return Err(Fault::Time);
        }
        self.limit.map_or(Ok(()), |limit| limit.check())
    }

    pub fn silence(&self) -> Duration {
        Duration::from_secs(self.silence.into())
    }
}

impl Limit {
    fn check(&self) -> Result<(), Fault> {
        if !DEGREES.contains(&self.at) || !DEGREES.contains(&self.well) {
            return Err(Fault::Value);
        }
        if self.is_beyond(self.well) || self.at == self.well {
            return Err(Fault::Order);
        }
        if !LASTS.contains(&self.lasts) {
            return Err(Fault::Time);
        }
        Ok(())
    }

    pub fn is_beyond(&self, value: i32) -> bool {
        match self.side {
            Side::Above => value > self.at,
            Side::Below => value < self.at,
        }
    }

    pub fn is_well(&self, value: i32) -> bool {
        match self.side {
            Side::Above => value <= self.well,
            Side::Below => value >= self.well,
        }
    }

    pub fn lasts(&self) -> Duration {
        Duration::from_secs(self.lasts.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn purpose(what_for: Use) -> Purpose {
        let sensor = ThingId {
            owner: [1; 16],
            name: "5F:temperature".into(),
        };
        Purpose::new(sensor, what_for)
    }

    #[test]
    fn each_answer_gives_an_automation_that_passes_the_check() {
        for what_for in [Use::Freezer, Use::Fridge, Use::Room, Use::Outside] {
            assert_eq!(purpose(what_for).check(), Ok(()), "{what_for:?}");
        }
        assert_eq!(purpose(Use::Outside).limit, None, "only shown");
    }

    #[test]
    fn nonsense_is_no_automation() {
        let with = |change: fn(&mut Limit)| {
            let mut purpose = purpose(Use::Freezer);
            change(purpose.limit.as_mut().unwrap());
            purpose.check()
        };
        assert_eq!(with(|limit| limit.at = i32::MAX), Err(Fault::Value));
        assert_eq!(with(|limit| limit.well = i32::MIN), Err(Fault::Value));
        assert_eq!(with(|limit| limit.well = limit.at), Err(Fault::Order));
        assert_eq!(with(|limit| limit.well = 0), Err(Fault::Order));
        assert_eq!(with(|limit| limit.side = Side::Below), Err(Fault::Order));
        assert_eq!(with(|limit| limit.lasts = 0), Err(Fault::Time));
        assert_eq!(with(|limit| limit.lasts = u32::MAX), Err(Fault::Time));
        for silence in [0, u32::MAX] {
            let mut purpose = purpose(Use::Outside);
            purpose.silence = silence;
            assert_eq!(purpose.check(), Err(Fault::Time));
        }
    }
}
