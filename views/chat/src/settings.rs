//! Changes a setting for whoever writes about it. The texts come from the list of the
//! settings, so a new one needs none here.

use alloc::{format, string::String};
use evolos_actions::{Call, Change, JobId, PageId, SettingId, SettingWish, setting_wish};
use evolos_setup::shown;

use crate::app::{Action, App};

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
    pub(crate) fn with_value(&mut self, call: Call) -> Result<Call, String> {
        match call {
            Call::Set(id, change) => {
                let value = self.setup.after(id, change)?;
                Ok(Call::Set(id, Change::To(value)))
            }
            Call::Undo if !self.setup.can_undo() => Err(NOTHING_TO_UNDO.into()),
            // The music opens as soon as somebody has agreed to install it.
            Call::Do(JobId::PlayMusic) if !self.has_part_for(Action::OpenMusic) => {
                Ok(Call::OpenPage(PageId::Music))
            }
            Call::Do(id) => {
                // Their pages can be closed, and then they do not know the models of now.
                self.name_strong_model();
                self.name_model_with_eyes();
                self.can_do(id).map(Call::Do)
            }
            _ => Ok(call),
        }
    }
}

/// What the text wants from a setting.
pub(crate) fn setting_call(text: &str) -> Option<Call> {
    Some(match setting_wish(text)? {
        SettingWish::Change(id, change) => Call::Set(id, change),
        SettingWish::Undo => Call::Undo,
    })
}

#[cfg(test)]
pub(crate) mod tests;
