//! What Setup says about sound: how loud it is, and whether it can be heard.

use alloc::{format, string::String};
use evolos_actions::{Call, Change, SettingId, SettingValue};
use evolos_elements::{
    content::Tone,
    flow::Flow,
    scene::{Button, Look, Scene},
};
use evolos_protocol::{MixerRequest, MixerState};

use crate::{Action, Effect, Setup};

#[derive(Default)]
pub struct Sound {
    /// `None` until its cell says something.
    pub(crate) state: Option<MixerState>,
    /// What a person chose. A new cell has to be told.
    chosen: Option<Loudness>,
    /// Before a person began to move the volume, until they let go.
    moved_from: Option<Loudness>,
    /// Before the last change, for whoever wants it back.
    before: Option<Loudness>,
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
            self.sound.moved_from = self.sound.moved_from.or(self.sound.loudness());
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
        let now = self.sound.loudness();
        self.sound.before = self.sound.moved_from.take().or(now);
        self.restore_loudness(loudness);
        self.effects.extend(self.settings.sound(loudness));
    }

    /// The value now, or why nobody can change it.
    pub(crate) fn sound_value(&self, id: SettingId) -> Result<SettingValue, &'static str> {
        let (has_output, volume, is_muted) = self
            .loudness()
            .ok_or("The sound of this PC is not ready yet.")?;
        match id {
            _ if !has_output => Err("EvolOS has nothing to play on in this PC."),
            SettingId::Volume => Ok(SettingValue::Percent(volume)),
            SettingId::Mute => Ok(SettingValue::On(is_muted)),
        }
    }

    pub(crate) fn set_sound(&mut self, value: SettingValue) {
        let Some(now) = self.sound.loudness() else {
            return;
        };
        self.set_loudness(match value {
            // Whoever changes the volume wants to hear something.
            SettingValue::Percent(volume) => Loudness {
                volume,
                is_muted: false,
            },
            SettingValue::On(is_muted) => Loudness { is_muted, ..now },
        });
    }

    pub(crate) fn can_restore_sound(&self) -> bool {
        self.sound.before.is_some()
    }

    pub(crate) fn undo_sound(&mut self) {
        if let Some(before) = self.sound.before.take() {
            self.set_loudness(before);
            // Taking it back is no change that somebody wants to take back.
            self.sound.before = None;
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
        let volume_by = |change| Action::Run(Call::Set(SettingId::Volume, change));
        let less = (volume > 0).then_some(volume_by(Change::Less));
        let more = (volume < 100).then_some(volume_by(Change::More));
        flow.add(|at| scene.counter(at, "Volume", &shown, less, more));
        let mute = Action::Run(Call::Set(SettingId::Mute, Change::Flip));
        flow.add(|at| scene.switch(at, "Mute", is_muted, Some(mute)));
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
    use crate::{Marked, Section, state::tests::Screen};
    use evolos_protocol::{SettingsRequest, keys};

    const LOUDER: Call = Call::Set(SettingId::Volume, Change::More);
    const FLIP: Call = Call::Set(SettingId::Mute, Change::Flip);
    const QUIETER: Call = Call::Set(SettingId::Volume, Change::Less);

    fn mute(on: bool) -> Call {
        Call::Set(SettingId::Mute, Change::To(SettingValue::On(on)))
    }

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
        setup.run(LOUDER);
        assert_eq!(setup.take_effects(), [], "nobody plays yet");
        setup.sound(state(&[]));
        assert_eq!(setup.sound.summary(), "Nothing to play on");
        setup.sound(state(&["Built-in sound"]));
        assert_eq!(setup.sound.summary(), "50 %");
        setup.run(LOUDER);
        let [volume, mute] = told(60, false);
        assert_eq!(setup.take_effects(), [volume, mute, saved("60")]);
        setup.run(FLIP);
        let [volume, mute] = told(60, true);
        assert_eq!(setup.take_effects(), [volume, mute, saved("60 muted")]);
        assert_eq!(setup.sound.summary(), "Muted");
        setup.play_at(35, false);
        assert_eq!(setup.take_effects(), told(35, false), "it still moves");
        setup.play_at(60, true);
        let [volume, mute] = told(60, false);
        assert_eq!(setup.take_effects(), [volume, mute, saved("60")]);
        assert_eq!(setup.loudness(), Some((true, 60, false)));
        setup.run(FLIP);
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
        setup.run(FLIP);
        for _ in 0..12 {
            setup.run(QUIETER);
        }
        assert_eq!(setup.sound.summary(), "0 %");
        for _ in 0..12 {
            setup.run(LOUDER);
        }
        assert_eq!(setup.sound.summary(), "100 %");
        setup.take_effects();
        setup.act(Action::TrySound);
        assert_eq!(setup.take_effects(), [Effect::Sound(MixerRequest::Try)]);
    }

    #[test]
    fn the_last_change_can_be_taken_back() {
        let mut setup = Setup::default();
        setup.sound(state(&["Built-in sound"]));
        assert!(!setup.can_undo());
        setup.run(mute(true));
        setup.run(LOUDER);
        assert_eq!(setup.loudness(), Some((true, 60, false)));
        setup.take_effects();
        setup.run(Call::Undo);
        assert_eq!(setup.loudness(), Some((true, 50, true)), "it was silent");
        let [volume, muted] = told(50, true);
        assert_eq!(setup.take_effects(), [volume, muted, saved("50 muted")]);
        assert!(!setup.can_undo());
        setup.run(Call::Undo);
        assert_eq!(setup.take_effects(), []);
        // Not to where the finger was a moment ago.
        for volume in [40, 30, 20] {
            setup.play_at(volume, volume == 20);
        }
        setup.run(Call::Undo);
        assert_eq!(setup.loudness(), Some((true, 50, true)));
    }

    #[test]
    fn nobody_sets_what_is_not_there() {
        let mut setup = Setup::default();
        let louder = |setup: &Setup| setup.after(SettingId::Volume, Change::More);
        assert!(louder(&setup).unwrap_err().contains("not ready"));
        setup.sound(state(&[]));
        assert!(louder(&setup).unwrap_err().contains("nothing to play on"));
        setup.run(LOUDER);
        assert_eq!(setup.take_effects(), []);
        setup.sound(state(&["Built-in sound"]));
        assert_eq!(louder(&setup), Ok(SettingValue::Percent(60)));
        assert_eq!(setup.facts("Tell me a joke"), "");
        let facts = setup.facts("How loud is it?");
        assert_eq!(facts, "This computer now has Sound, Volume: 50 %.\n");
    }

    #[test]
    fn the_keyboard_stays_at_the_switch() {
        let mut screen = Screen::full();
        screen.setup.sound(state(&["Built-in sound"]));
        screen.open(Section::Sound);
        let mute = Action::Run(Call::Set(SettingId::Mute, Change::Flip));
        assert!(screen.is_shown(mute));
        let before = screen.setup.mark(mute);
        screen.setup.focus = Some(mute);
        assert_eq!(screen.press(keys::ENTER), Some(mute));
        assert_eq!(screen.setup.focus, Some(mute));
        assert_eq!(screen.setup.loudness(), Some((true, 50, true)));
        assert!(screen.is_shown(mute));
        assert_ne!(
            screen.setup.mark(mute),
            before,
            "an old click must not end the silence"
        );
    }
}
