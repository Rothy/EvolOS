//! Changes a setting for whoever writes about it. The texts come from the list of the
//! settings, so a new one needs none here.

use alloc::{format, string::String};
use evolos_actions::{Call, Change, SettingId, SettingWish, setting_wish};
use evolos_setup::shown;

use crate::{app::App, wish::sentence};

const NOTHING_TO_UNDO: &str = "There is no change to take back.";

/// Such as "Volume: 60 %".
fn described(id: SettingId, change: Change) -> String {
    let name = id.setting().path.last().unwrap_or(&"");
    match change {
        Change::To(value) => format!("{name}: {}", shown(value)),
        Change::More => format!("{name}: more"),
        Change::Less => format!("{name}: less"),
        Change::Flip => String::from(*name),
    }
}

/// What the chat says about a change, as a question if it still needs a yes.
pub(crate) fn told(id: SettingId, change: Change, is_done: bool) -> String {
    let what = described(id, change);
    match is_done {
        true => format!("{what}. Write \"undo\" to take it back."),
        false => format!("{what}?"),
    }
}

/// What exactly somebody agrees to.
pub(crate) fn agreed_to(call: Call) -> String {
    match call {
        Call::Set(id, change) => format!("{}.", described(id, change)),
        _ => String::new(),
    }
}

impl App {
    /// Puts the value into a change, so that a person agrees to exactly that. Says why, if
    /// it cannot be done.
    pub(crate) fn with_value(&self, call: Call) -> Result<Call, String> {
        match call {
            Call::Set(id, change) => {
                let value = self.setup.after(id, change)?;
                Ok(Call::Set(id, Change::To(value)))
            }
            Call::Undo if !self.setup.can_undo() => Err(NOTHING_TO_UNDO.into()),
            _ => Ok(call),
        }
    }

    /// Whether the text was about a setting.
    pub(crate) fn follow_setting(&mut self, text: &str) -> bool {
        let call = match setting_wish(text) {
            None => return false,
            Some(SettingWish::Change(id, change)) => Call::Set(id, change),
            Some(SettingWish::Undo) => Call::Undo,
        };
        self.editor.clear();
        self.hint = Some(match self.with_value(call) {
            Ok(call) => {
                self.request(call, true);
                (sentence(call, true), false)
            }
            Err(problem) => (problem, true),
        });
        true
    }
}

#[cfg(test)]
pub(crate) mod tests;
