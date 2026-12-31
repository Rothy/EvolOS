//! A question about a function stays about exactly this one. Another computer of the unit can
//! change it while a person reads the question.

use evolos_device::{Function, PublicKey};
use evolos_protocol::{DeviceProblem, FunctionInfo, Said};

use crate::{Devices, explain, state::Question};

/// A function as it was when somebody was asked about it.
pub(crate) struct Asked {
    device: PublicKey,
    function: Function,
    said: Said,
}

impl Asked {
    fn is(&self, one: &FunctionInfo) -> bool {
        one.function == self.function && one.said == self.said
    }
}

impl Devices {
    /// The open question is about the function at this place of this device.
    pub(crate) fn note_asked(&mut self, device: PublicKey, place: usize) {
        let one = self
            .device(device)
            .and_then(|device| device.functions.get(place));
        self.asked = one.map(|one| Asked {
            device,
            function: one.function.clone(),
            said: one.said.clone(),
        });
    }

    /// Follows the function to its new place. If it is not the same any more, nobody agrees
    /// to it by accident.
    pub(crate) fn check_asked(&mut self, key: PublicKey) {
        let asked = self.asked.as_ref().filter(|asked| asked.device == key);
        // What the open dialog saves itself changes the function, too.
        let (Some(asked), None) = (asked, self.draft.saving) else {
            return;
        };
        let Some(device) = self.device(key) else {
            return;
        };
        if device.functions.len() < usize::from(device.info.functions) {
            // The others are still on their way.
            return;
        }
        let place = device.functions.iter().position(|one| asked.is(one));
        let name = &asked.function.name;
        let has_name = device
            .functions
            .iter()
            .any(|one| one.function.name == *name);
        match (&mut self.question, place) {
            (Some(Question::Switch(old, _) | Question::Function(Some(old))), Some(place)) => {
                *old = place;
            }
            (_, Some(_)) => {}
            (Some(Question::Use), None) => {
                // If it is gone, the dialog says that by itself.
                if has_name {
                    self.step_back();
                    self.draft.problem = explain(&DeviceProblem::ChangedMeanwhile);
                }
            }
            (_, None) => {
                self.close_dialog();
                if let Some(device) = self.find(key) {
                    device.problem = Some(explain(&DeviceProblem::ChangedMeanwhile));
                }
            }
        }
    }
}
