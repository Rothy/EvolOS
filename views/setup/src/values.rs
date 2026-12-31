//! The settings that a button, a sentence and a model change in the same way, see
//! [`evolos_actions::SETTINGS`].

use alloc::{format, string::String};
use evolos_actions::{Change, SETTINGS, SettingId, SettingValue};

use crate::Setup;

/// As on the screen.
pub fn shown(value: SettingValue) -> String {
    match value {
        SettingValue::Percent(percent) => format!("{percent} %"),
        SettingValue::On(true) => "on".into(),
        SettingValue::On(false) => "off".into(),
    }
}

impl Setup {
    /// The value now, or why nobody can change it.
    pub fn now(&self, id: SettingId) -> Result<SettingValue, &'static str> {
        match id {
            SettingId::Volume | SettingId::Mute => self.sound_value(id),
        }
    }

    /// The value that the setting gets.
    pub fn after(&self, id: SettingId, change: Change) -> Result<SettingValue, &'static str> {
        let after = change.from(id, self.now(id)?);
        after.ok_or("This setting does not have such a value.")
    }

    pub(crate) fn set(&mut self, id: SettingId, change: Change) {
        if let Ok(value) = self.after(id, change) {
            match id {
                SettingId::Volume | SettingId::Mute => self.set_sound(value),
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        self.can_restore_sound()
    }

    pub(crate) fn undo(&mut self) {
        self.undo_sound();
    }

    /// What a model has to know about the settings that a question can be about.
    pub fn facts(&self, question: &str) -> String {
        let meant = SETTINGS.iter().filter(|one| one.is_meant_in(question));
        meant
            .filter_map(|one| {
                let value = shown(self.now(one.id).ok()?);
                let path = one.path.join(", ");
                Some(format!("This computer now has {path}: {value}.\n"))
            })
            .collect()
    }
}
