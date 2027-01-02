//! Which automations a device can carry out by itself, and with which rule. The device has to
//! do exactly the same as EvolOS would, because the sentence stays the same.

use evolos_device::TIMES;
use evolos_protocol::{OutputRule, Plan, PlanDoes, PlanStart, RuleWhen, Side, Target, ThingId};

use crate::running::margin;

/// The output and its rule. `None` if only EvolOS can do it.
pub fn rule_of(plan: &Plan) -> Option<(ThingId, OutputRule)> {
    let Target::Output(output) = &plan.target else {
        return None;
    };
    // A device has no clock.
    if plan.between.is_some() {
        return None;
    }
    let (start, when) = match (&plan.start, plan.does) {
        // A device waits only for an input that goes on.
        (PlanStart::Contact { thing, on: true }, PlanDoes::OnFor(seconds)) => {
            let time = seconds.checked_mul(1000);
            let time = time.filter(|time| TIMES.contains(time))?;
            let input = thing.clone();
            (thing, RuleWhen::Pressed { input, time })
        }
        (PlanStart::Value { sensor, side, at }, PlanDoes::While) => {
            let (on, off) = limits(*side, *at)?;
            let when = RuleWhen::Measured {
                sensor: sensor.clone(),
                on,
                off,
            };
            (sensor, when)
        }
        _ => return None,
    };
    let rule = OutputRule {
        runs: true,
        when,
        longest: None,
    };
    // Between two devices, one of them can fail while the other one goes on.
    (start.owner == output.owner).then(|| (output.clone(), rule))
}

/// Here, a value has to be beyond the limit. On a device, it counts from the limit on.
fn limits(side: Side, at: i32) -> Option<(i32, i32)> {
    let margin = i32::try_from(margin(at)).ok()?;
    match side {
        Side::Above => Some((at.checked_add(1)?, at.checked_sub(margin)?)),
        Side::Below => Some((at.checked_sub(1)?, at.checked_add(margin)?)),
    }
}

#[cfg(test)]
mod tests {
    use evolos_protocol::EVERY_DAY;

    use super::*;

    fn id(owner: u8, name: &str) -> ThingId {
        ThingId {
            owner: [owner; 16],
            name: name.into(),
        }
    }

    fn button() -> PlanStart {
        PlanStart::Contact {
            thing: id(1, "button"),
            on: true,
        }
    }

    fn warm(side: Side, at: i32) -> PlanStart {
        let sensor = id(1, "5F:temperature");
        PlanStart::Value { sensor, side, at }
    }

    fn plan(start: PlanStart, does: PlanDoes) -> Plan {
        Plan {
            net: 1,
            start,
            between: None,
            target: Target::Output(id(1, "lamp")),
            does,
            runs: true,
        }
    }

    #[test]
    fn a_button_and_a_lamp_on_one_device_need_no_evolos() {
        let (output, rule) = rule_of(&plan(button(), PlanDoes::OnFor(300))).unwrap();
        assert_eq!(output, id(1, "lamp"));
        let when = RuleWhen::Pressed {
            input: id(1, "button"),
            time: 300_000,
        };
        let expected = OutputRule {
            runs: true,
            when,
            longest: None,
        };
        assert_eq!(rule, expected);
    }

    /// EvolOS switches on above 24 and off at 23.52, and so does the device.
    #[test]
    fn a_device_has_the_same_limits_as_evolos() {
        let limits = |side, at| {
            let (_, rule) = rule_of(&plan(warm(side, at), PlanDoes::While))?;
            match rule.when {
                RuleWhen::Measured { on, off, .. } => Some((on, off)),
                _ => None,
            }
        };
        assert_eq!(limits(Side::Above, 24_000), Some((24_001, 23_520)));
        assert_eq!(limits(Side::Below, 5_000), Some((4_999, 5_200)));
        assert_eq!(limits(Side::Above, -18_000), Some((-17_999, -18_360)));
        assert_eq!(limits(Side::Above, i32::MAX), None);
        assert_eq!(limits(Side::Below, i32::MIN), None);
    }

    #[test]
    fn everything_else_stays_in_evolos() {
        let fits = |plan: &Plan| rule_of(plan).is_some();
        let usual = plan(button(), PlanDoes::OnFor(300));
        assert!(fits(&usual));
        let opens = PlanStart::Contact {
            thing: id(1, "door"),
            on: false,
        };
        let daily = PlanStart::At {
            minute: 480,
            days: EVERY_DAY,
        };
        let far = PlanStart::Contact {
            thing: id(2, "button"),
            on: true,
        };
        for start in [opens, daily, far] {
            assert!(!fits(&plan(start, PlanDoes::OnFor(300))));
        }
        for does in [
            PlanDoes::TurnsOn,
            PlanDoes::TurnsOff,
            PlanDoes::Turns,
            PlanDoes::While,
            PlanDoes::OnFor(86_401),
            PlanDoes::OnFor(u32::MAX),
        ] {
            assert!(!fits(&plan(button(), does)), "{does:?}");
        }
        assert!(!fits(&plan(warm(Side::Above, 24_000), PlanDoes::OnFor(60))));
        let at_night = Plan {
            between: Some((1320, 360)),
            ..usual.clone()
        };
        let group = Plan {
            target: Target::Group(1),
            ..usual
        };
        assert!(!fits(&at_night) && !fits(&group));
    }
}
