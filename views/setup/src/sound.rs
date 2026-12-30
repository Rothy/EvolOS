//! What Setup says about sound: how loud it is, and whether it can be heard.

use alloc::{format, string::String};
use evolos_elements::{
    content::Tone,
    flow::Flow,
    scene::{Button, Look, Scene},
};
use evolos_protocol::{MixerRequest, MixerState};

use crate::{Action, Effect, Setup};

/// Between two steps of the volume.
const STEP: u8 = 10;

#[derive(Default)]
pub struct Sound {
    /// `None` until its cell says something.
    pub(crate) state: Option<MixerState>,
    /// What a person chose. A new cell has to be told.
    chosen: Option<Loudness>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loudness {
    pub volume: u8,
    pub is_muted: bool,
}

impl Sound {
    fn loudness(&self) -> Option<Loudness> {
        let state = self.state.as_ref()?;
        let now = Loudness {
            volume: state.volume,
            is_muted: state.is_muted,
        };
        Some(self.chosen.unwrap_or(now))
    }

    /// In a few words.
    pub(crate) fn summary(&self) -> String {
        let has_output = self.state.as_ref().is_some_and(|it| !it.outputs.is_empty());
        match self.loudness() {
            None => "Starting".into(),
            Some(_) if !has_output => "Nothing to play on".into(),
            Some(Loudness { is_muted: true, .. }) => "Muted".into(),
            Some(Loudness { volume, .. }) => format!("{volume} %"),
        }
    }
}

impl Setup {
    pub fn sound_connected(&mut self) {
        self.sound.state = None;
        self.tell_loudness();
    }

    pub fn sound_lost(&mut self) {
        self.sound.state = None;
    }

    pub fn sound(&mut self, state: MixerState) {
        self.sound.state = Some(state);
    }

    /// Whether something plays, the volume in percent, and whether it is muted.
    pub fn loudness(&self) -> Option<(bool, u8, bool)> {
        let has_output = !self.sound.state.as_ref()?.outputs.is_empty();
        let Loudness { volume, is_muted } = self.sound.loudness()?;
        Some((has_output, volume, is_muted))
    }

    /// While a person still moves the volume, nothing is saved.
    pub fn play_at(&mut self, volume: u8, is_last: bool) {
        let loudness = Loudness {
            volume: volume.min(100),
            is_muted: false,
        };
        if is_last {
            self.set_loudness(loudness);
        } else {
            self.restore_loudness(loudness);
        }
    }

    fn tell_loudness(&mut self) {
        if let Some(Loudness { volume, is_muted }) = self.sound.chosen {
            let requests = [MixerRequest::Volume(volume), MixerRequest::Mute(is_muted)];
            self.effects.extend(requests.map(Effect::Sound));
        }
    }

    pub(crate) fn restore_loudness(&mut self, loudness: Loudness) {
        self.sound.chosen = Some(loudness);
        self.tell_loudness();
    }

    pub(crate) fn set_loudness(&mut self, loudness: Loudness) {
        self.restore_loudness(loudness);
        self.effects.extend(self.settings.sound(loudness));
    }

    /// Whoever changes the volume wants to hear something.
    pub(crate) fn change_volume(&mut self, louder: bool) {
        if let Some(Loudness { volume, .. }) = self.sound.loudness() {
            let volume = match louder {
                true => volume.saturating_add(STEP).min(100),
                false => volume.saturating_sub(STEP),
            };
            let is_muted = false;
            self.set_loudness(Loudness { volume, is_muted });
        }
    }

    pub(crate) fn mute(&mut self) {
        if let Some(Loudness { volume, is_muted }) = self.sound.loudness() {
            let is_muted = !is_muted;
            self.set_loudness(Loudness { volume, is_muted });
        }
    }

    pub(crate) fn draw_sound(&self, scene: &mut Scene<Action>, flow: &mut Flow) {
        let (Some(state), Some(loudness)) = (&self.sound.state, self.sound.loudness()) else {
            flow.add(|at| scene.alert(at, Tone::Info, "The sound starts", ""));
            return;
        };
        if state.outputs.is_empty() {
            let text = "EvolOS plays through sound that is built into the PC. Hardware shows \
                        what else this PC has.";
            flow.add(|at| scene.alert(at, Tone::Info, "Nothing to play on", text));
            return;
        }
        let Loudness { volume, is_muted } = loudness;
        let shown = format!("{volume} %");
        let less = (volume > 0).then_some(Action::Volume(false));
        let more = (volume < 100).then_some(Action::Volume(true));
        flow.add(|at| scene.counter(at, "Volume", &shown, less, more));
        flow.add(|at| scene.switch(at, "Mute", is_muted, Some(Action::Mute)));
        let label = if state.is_trying {
            "Playing"
        } else {
            "Play a melody"
        };
        let action = (!state.is_trying).then_some(Action::TrySound);
        flow.add(|at| scene.buttons(at, &[Button::new(action, label, Look::Outlined)]));
        let text = "It plays left, then right, then on both sides. Speakers rest while \
                    headphones are plugged in.";
        flow.near(|at| scene.note(at, text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::SettingsRequest;

    fn state(outputs: &[&str]) -> MixerState {
        MixerState {
            outputs: outputs.iter().map(|&name| name.into()).collect(),
            volume: 50,
            ..MixerState::default()
        }
    }

    fn told(volume: u8, is_muted: bool) -> [Effect; 2] {
        [MixerRequest::Volume(volume), MixerRequest::Mute(is_muted)].map(Effect::Sound)
    }

    fn saved(value: &str) -> Effect {
        Effect::Settings(SettingsRequest::Set {
            name: "sound".into(),
            value: value.into(),
        })
    }

    #[test]
    fn a_choice_is_told_saved_and_told_again() {
        let mut setup = Setup::default();
        assert_eq!(setup.sound.summary(), "Starting");
        setup.act(Action::Volume(true));
        assert_eq!(setup.take_effects(), [], "nobody plays yet");
        setup.sound(state(&[]));
        assert_eq!(setup.sound.summary(), "Nothing to play on");
        setup.sound(state(&["Built-in sound"]));
        assert_eq!(setup.sound.summary(), "50 %");
        setup.act(Action::Volume(true));
        let [volume, mute] = told(60, false);
        assert_eq!(setup.take_effects(), [volume, mute, saved("60")]);
        setup.act(Action::Mute);
        let [volume, mute] = told(60, true);
        assert_eq!(setup.take_effects(), [volume, mute, saved("60 muted")]);
        assert_eq!(setup.sound.summary(), "Muted");
        setup.play_at(35, false);
        assert_eq!(setup.take_effects(), told(35, false), "it still moves");
        setup.play_at(60, true);
        let [volume, mute] = told(60, false);
        assert_eq!(setup.take_effects(), [volume, mute, saved("60")]);
        assert_eq!(setup.loudness(), Some((true, 60, false)));
        setup.act(Action::Mute);
        setup.take_effects();
        // Its cell started again.
        setup.sound_lost();
        setup.sound_connected();
        assert_eq!(setup.take_effects(), told(60, true));
    }

    #[test]
    fn the_volume_has_two_ends_and_ends_the_silence() {
        let mut setup = Setup::default();
        setup.sound(state(&["Built-in sound"]));
        setup.act(Action::Mute);
        for _ in 0..12 {
            setup.act(Action::Volume(false));
        }
        assert_eq!(setup.sound.summary(), "0 %");
        for _ in 0..12 {
            setup.act(Action::Volume(true));
        }
        assert_eq!(setup.sound.summary(), "100 %");
        setup.take_effects();
        setup.act(Action::TrySound);
        assert_eq!(setup.take_effects(), [Effect::Sound(MixerRequest::Try)]);
    }
}
