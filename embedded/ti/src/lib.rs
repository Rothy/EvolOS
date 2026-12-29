//! What the two lights of a device say. Needs no hardware.

#![cfg_attr(not(test), no_std)]

/// What a person can see from outside.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sign {
    /// EvolOS runs: the lights take turns, one second each.
    Runs,
    /// Something went wrong: both blink together, five times a second.
    Failed,
}

/// Which lights are on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lights {
    pub first: bool,
    pub second: bool,
}

impl Sign {
    pub fn step_milliseconds(self) -> u32 {
        match self {
            Sign::Runs => 1000,
            Sign::Failed => 100,
        }
    }

    pub fn lights(self, step: u32) -> Lights {
        let is_even = step.is_multiple_of(2);
        Lights {
            first: is_even,
            second: is_even == (self == Sign::Failed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_one_light_is_on_while_evolos_runs() {
        for step in [0, 1, 2, 3, u32::MAX] {
            let lights = Sign::Runs.lights(step);
            assert_ne!(lights.first, lights.second);
            assert_ne!(lights, Sign::Runs.lights(step.wrapping_add(1)));
        }
    }

    #[test]
    fn both_lights_blink_together_after_a_mistake() {
        for step in 0..4 {
            let lights = Sign::Failed.lights(step);
            assert_eq!(lights.first, lights.second);
            assert_ne!(lights, Sign::Failed.lights(step + 1));
        }
    }
}
