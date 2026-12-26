//! The ability `time`, and the clock behind it.

use alloc::{boxed::Box, format, rc::Rc, string::String, vec::Vec};
use core::cell::Cell;
use evolos_script::{Host, Value};

use crate::single;

const DAY: i64 = 86_400;

/// The time that a view knows. It only moves when somebody sets it.
#[derive(Clone, Debug, Default)]
pub struct Clock {
    /// Seconds since 1970, in the time of the user.
    pub now: Rc<Cell<f64>>,
    /// Whether a program looked at it.
    pub asked: Rc<Cell<bool>>,
}

impl Clock {
    pub fn host(&self, abilities: &[String], seed: u64) -> Box<dyn Host> {
        let abilities = evolos_view_parts::ABILITIES
            .iter()
            .copied()
            .filter(|ability| abilities.iter().any(|name| name == ability));
        Box::new(Outside {
            clock: self.clone(),
            abilities: abilities.collect(),
            seed,
        })
    }
}

struct Outside {
    clock: Clock,
    abilities: Vec<&'static str>,
    seed: u64,
}

impl Host for Outside {
    fn abilities(&self) -> &[&str] {
        &self.abilities
    }

    fn call(&mut self, ability: &str, function: &str, _: &[Value]) -> Result<Value, String> {
        if (ability, function) != ("time", "now") {
            return Err(format!(
                "There is no `{ability}.{function}`, only `time.now()`."
            ));
        }
        self.clock.asked.set(true);
        Ok(moment(self.clock.now.get()))
    }

    fn seed(&mut self) -> u64 {
        self.seed
    }
}

fn moment(now: f64) -> Value {
    let stamp = libm::floor(now) as i64;
    let (days, seconds) = (stamp.div_euclid(DAY), stamp.rem_euclid(DAY));
    let (year, month, day) = single::calendar(days);
    let parts = [
        ("year", year),
        ("month", month),
        ("day", day),
        // The first of January in 1970 was a Thursday, and 0 is a Sunday.
        ("weekday", (days + 4).rem_euclid(7)),
        ("hour", seconds / 3600),
        ("minute", seconds / 60 % 60),
        ("second", seconds % 60),
        ("stamp", stamp),
    ];
    let number = |(name, number): (&str, i64)| (name.into(), Value::Number(number as f64));
    Value::new_object(parts.into_iter().map(number).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_has_all_its_parts() {
        let now = moment(1_798_124_645.7);
        let text = evolos_script::json::Json::of(&now).write(false);
        for part in [
            "\"year\":2026",
            "\"month\":12",
            "\"day\":24",
            "\"weekday\":4",
            "\"hour\":15",
            "\"minute\":4",
            "\"second\":5",
            "\"stamp\":1798124645",
        ] {
            let text = text.replace(' ', "");
            assert!(text.contains(part), "{part} is missing in {text}");
        }
    }
}
