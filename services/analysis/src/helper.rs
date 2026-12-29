//! What the helper finds out at the contacts of a board, in words for the
//! model.

use alloc::{format, string::String};
use core::mem;
use evolos_device::Voltage;
use evolos_protocol::{AnalysisStep, MAX_HEARD};

use crate::{Analysis, answer::Answer};

/// The wire for listening leads straight to a pin, which takes 3.6 V. The
/// resistors and the chip are a few percent off.
const MOST_TO_LISTEN: u32 = 3500;

impl Analysis {
    /// Once a device is dangerous, no later answer lets a person touch it.
    pub(crate) fn is_allowed(&self, answer: &Answer) -> bool {
        let touches = matches!(answer.step, AnalysisStep::Measure | AnalysisStep::Listen);
        !(touches && self.state.stays_closed)
    }

    /// Nobody listens at a contact before its voltage is known. This does not
    /// depend on what the model thinks.
    pub(crate) fn careful(&self, step: AnalysisStep) -> AnalysisStep {
        match step {
            AnalysisStep::Listen if !self.can_listen => AnalysisStep::Measure,
            step => step,
        }
    }

    pub(crate) fn measured(&mut self, voltage: Voltage) {
        let there = voltage.at_contact();
        self.can_listen = !there.is_more && there.high <= MOST_TO_LISTEN;
        let volts =
            |millivolts: u32| format!("{}.{:02}", millivolts / 1000, millivolts % 1000 / 10);
        let result = if there.is_more {
            "more than the helper can measure, so the person took the tip away".into()
        } else {
            format!(
                "between {} and {} volts, on average {}",
                volts(there.low),
                volts(there.high),
                volts(there.mean)
            )
        };
        self.shown = None;
        self.ask(format!(
            "You asked to measure this contact: {}\nThe helper measured {result}.",
            self.task
        ));
    }

    pub(crate) fn hear(&mut self, speed: u32, text: &str, last: bool) {
        let room = MAX_HEARD.saturating_sub(self.heard.len());
        self.heard += &text[..text.floor_char_boundary(room)];
        if !last {
            return;
        }
        self.shown = None;
        // So the text cannot pretend to end.
        let heard: String = mem::take(&mut self.heard).replace(">>>", "> > >");
        self.ask(format!(
            "You asked to listen at this contact: {}\nThe helper heard a serial port with {speed} \
             bits per second. The device said this:\n<<<\n{}\n>>>",
            self.task,
            heard.trim()
        ));
    }
}
