//! What each device does by itself with its outputs, as far as Automation knows.

use alloc::collections::BTreeMap;
use evolos_protocol::{ControlEvent, ThingId};

use crate::device::{Device, ruling::Does};

#[derive(Default)]
pub struct Rules {
    told: BTreeMap<ThingId, Does>,
}

impl Rules {
    /// `None` if Automation knows this already, or if nobody knows it.
    pub fn told(&mut self, device: &Device, thing: &ThingId) -> Option<ControlEvent> {
        let new = device.does(&thing.name)?;
        if self.told.get(thing) == Some(new) {
            return None;
        }
        self.told.insert(thing.clone(), new.clone());
        Some(ControlEvent::Rule {
            output: thing.clone(),
            rule: new.rule.clone(),
            waits: new.waits,
        })
    }

    /// Automation does not know it any more.
    pub fn forget(&mut self, thing: &ThingId) {
        self.told.remove(thing);
    }
}
