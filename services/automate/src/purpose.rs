//! What a sensor is for, and what follows from that. A person only chooses the
//! purpose, the numbers come with it. See docs/adr/0052-automation.md

use alloc::string::String;
use core::{ops::RangeInclusive, time::Duration};
use evolos_device::MAX_NAME;
use evolos_protocol::{Limit, Side, ThingId, Use};
use serde::{Deserialize, Serialize};

/// A test in QEMU cannot wait for half an hour, so it builds with shorter ones.
pub const MINUTE: u32 = match option_env!("EVOLOS_TEST_MINUTE") {
    Some(seconds) => match u32::from_str_radix(seconds, 10) {
        Ok(seconds) => seconds,
        Err(_) => panic!("EVOLOS_TEST_MINUTE is no number"),
    },
    None => 60,
};
/// In a large home, a value comes only every four to five minutes, because the
/// devices take turns.
const SILENCE: RangeInclusive<u32> = 10 * MINUTE..=24 * 60 * MINUTE;
const LASTS: RangeInclusive<u32> = MINUTE..=24 * 60 * MINUTE;
/// What sensors for a home can measure, in thousandths of a degree.
const DEGREES: RangeInclusive<i32> = -100_000..=150_000;

/// One automation. It lives and dies as a whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Purpose {
    pub sensor: ThingId,
    pub what_for: Use,
    /// `None` if the value is only shown.
    pub limit: Option<Limit>,
    /// Seconds without a new value after which it does not work any more.
    pub silence: u32,
    /// It was well once, so it counts from then on. After a restart, a freezer that
    /// thaws must not look like one that is still warm.
    pub has_settled: bool,
    pub is_quiet: bool,
    /// The name of the device, for a sensor that does not come back.
    pub from: String,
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
    /// No device can have such a long one.
    Name,
}

impl Purpose {
    /// The recipe for this answer.
    pub fn new(sensor: ThingId, from: String, what_for: Use) -> Self {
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
            Use::Outside | Use::Other => None,
        };
        Purpose {
            sensor,
            what_for,
            limit,
            silence: 30 * MINUTE,
            has_settled: false,
            is_quiet: false,
            from,
        }
    }

    /// Everything that was saved, or that a model made, has to pass this first.
    pub fn check(&self) -> Result<(), Fault> {
        if self.sensor.name.len() > MAX_NAME || self.from.len() > MAX_NAME {
            return Err(Fault::Name);
        }
        if !SILENCE.contains(&self.silence) {
            return Err(Fault::Time);
        }
        self.limit.map_or(Ok(()), |limit| check(&limit))
    }

    pub fn silence(&self) -> Duration {
        Duration::from_secs(self.silence.into())
    }
}

fn check(limit: &Limit) -> Result<(), Fault> {
    if !DEGREES.contains(&limit.at) || !DEGREES.contains(&limit.well) {
        return Err(Fault::Value);
    }
    if is_beyond(limit, limit.well) || limit.at == limit.well {
        return Err(Fault::Order);
    }
    if !LASTS.contains(&limit.lasts) {
        return Err(Fault::Time);
    }
    Ok(())
}

pub fn is_beyond(limit: &Limit, value: i32) -> bool {
    match limit.side {
        Side::Above => value > limit.at,
        Side::Below => value < limit.at,
    }
}

pub fn is_well(limit: &Limit, value: i32) -> bool {
    match limit.side {
        Side::Above => value <= limit.well,
        Side::Below => value >= limit.well,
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
        Purpose::new(sensor, "Board".into(), what_for)
    }

    #[test]
    fn each_answer_gives_an_automation_that_passes_the_check() {
        for what_for in [
            Use::Freezer,
            Use::Fridge,
            Use::Room,
            Use::Outside,
            Use::Other,
        ] {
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
