//! The settings that a button, a sentence and a model change in the same way, see
//! [`evolos_actions::SETTINGS`].

use alloc::{format, string::String};
use evolos_actions::{Change, SETTINGS, SettingId, SettingValue};
use evolos_protocol::{UpdateMode, UpdateState};

use crate::{Setup, sound::Loudness, updates::MODES};

/// How something was before the last change, for whoever wants it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Before {
    Sound(Loudness),
    Updates(UpdateMode),
}

/// As on the screen.
pub fn shown(value: SettingValue) -> String {
    match value {
        SettingValue::Percent(percent) => format!("{percent} %"),
        SettingValue::On(true) => "on".into(),
        SettingValue::On(false) => "off".into(),
        // The only one so far.
        SettingValue::Choice(place) => {
            let mode = MODES.get(usize::from(place));
            mode.map_or("", |mode| mode.1).into()
        }
    }
}

impl Setup {
    /// The value now, or why nobody can change it.
    pub fn now(&self, id: SettingId) -> Result<SettingValue, &'static str> {
        match id {
            SettingId::Volume | SettingId::Mute => self.sound_value(id),
            SettingId::Updates => match self.updates.state {
                Some(UpdateState::NoKey) => Err("This build of EvolOS gets no updates."),
                Some(UpdateState::NoRoom) => Err("There is no room for updates on this PC."),
                _ => {
                    let place = MODES.iter().position(|one| one.0 == self.updates.mode);
                    Ok(SettingValue::Choice(place.unwrap_or(0) as u8))
                }
            },
        }
    }

    /// The value that the setting gets.
    pub fn after(&self, id: SettingId, change: Change) -> Result<SettingValue, &'static str> {
        let after = change.from(id, self.now(id)?);
        after.ok_or("This setting does not have such a value.")
    }

    pub(crate) fn set(&mut self, id: SettingId, change: Change) {
        match (id, self.after(id, change)) {
            (SettingId::Volume | SettingId::Mute, Ok(value)) => self.set_sound(value),
            (SettingId::Updates, Ok(SettingValue::Choice(place))) => {
                if let Some(mode) = MODES.get(usize::from(place)) {
                    self.choose_update_mode(mode.0);
                }
            }
            _ => {}
        }
    }

    pub fn can_undo(&self) -> bool {
        self.before.is_some()
    }

    pub(crate) fn undo(&mut self) {
        match self.before.take() {
            Some(Before::Sound(loudness)) => self.set_loudness(loudness),
            Some(Before::Updates(mode)) => self.choose_update_mode(mode),
            None => {}
        }
        // Taking it back is no change that somebody wants to take back.
        self.before = None;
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
