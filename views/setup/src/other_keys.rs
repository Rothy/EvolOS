//! Keys on a stick that the disk EvolOS runs from does not have. A person
//! agrees to copy them, and no model can.

use evolos_elements::{
    content::Tone,
    flow::Flow,
    scene::{Button, Look, Scene},
};
use evolos_protocol::{KeysState, SettingsRequest};

use crate::{Action, Effect, Setup, state::Question};

pub(crate) const COPY: &str = "Copy the keys";

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct OtherKeys {
    /// The number of the stick that has them.
    stick: Option<u32>,
    copy: Copy,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Copy {
    #[default]
    None,
    Runs,
    Done,
    Failed,
}

impl OtherKeys {
    /// The program that copies them started again.
    pub fn connected(&mut self) {
        self.stick = None;
        if self.copy == Copy::Runs {
            self.copy = Copy::Failed;
        }
    }

    pub fn found(&mut self, stick: Option<u32>) {
        self.stick = stick;
        if stick.is_some() && self.copy != Copy::Runs {
            self.copy = Copy::None;
        }
    }

    pub fn copied(&mut self, is_done: bool) {
        self.copy = if is_done {
            self.stick = None;
            Copy::Done
        } else {
            Copy::Failed
        };
    }

    /// Setup opens again, so old news are over.
    pub fn seen(&mut self) {
        if self.copy != Copy::Runs {
            self.copy = Copy::None;
        }
    }
}

impl Setup {
    /// The stick whose keys can be copied now.
    pub(crate) fn copyable(&self) -> Option<u32> {
        let is_free = self.other_keys.copy != Copy::Runs && !self.library.is_loading();
        self.other_keys.stick.filter(|_| is_free)
    }

    /// Takes the question back if it is about a stick that is gone.
    pub(crate) fn check_keys_question(&mut self) {
        if let Some(Question::CopyKeys(stick)) = self.question
            && self.copyable() != Some(stick)
        {
            self.question = None;
        }
    }

    pub(crate) fn copy_keys(&mut self, disk: u32) {
        if self.copyable() == Some(disk) {
            self.other_keys.copy = Copy::Runs;
            let request = SettingsRequest::CopyKeys { disk };
            self.effects.push(Effect::Settings(request));
        }
    }

    pub(crate) fn keys_question(&self) -> &'static str {
        match self.keys.state {
            KeysState::Unknown | KeysState::NoFile => {
                "The file keys.kdbx is copied from the stick to the disk that EvolOS runs from. \
                 It stays locked with its passphrase, and the stick stays as it is."
            }
            _ => {
                "The file keys.kdbx of the stick replaces the one on the disk that EvolOS runs \
                 from. Nobody can bring the old one back. The new one stays locked with its \
                 passphrase, and the stick stays as it is."
            }
        }
    }

    pub(crate) fn draw_other_keys(&self, scene: &mut Scene<Action>, flow: &mut Flow) {
        let news = match self.other_keys.copy {
            Copy::Done if self.keys.state != KeysState::Open => {
                let text =
                    "You can take out the stick. Further down, enter the passphrase of the keys.";
                Some((Tone::Success, "The keys are on the disk now", text))
            }
            Copy::None | Copy::Done => None,
            Copy::Runs => {
                let text = "Leave the stick plugged in and this PC switched on.";
                Some((Tone::Info, "Copying the keys", text))
            }
            Copy::Failed => {
                let text = "The keys on the disk are as they were. Plug in the stick, then try \
                            again.";
                Some((Tone::Danger, "The keys were not copied", text))
            }
        };
        if let Some((tone, title, text)) = news {
            flow.add(|at| scene.alert(at, tone, title, text));
        }
        if self.other_keys.stick.is_none() || self.other_keys.copy == Copy::Runs {
            return;
        }
        let title = match self.keys.state {
            KeysState::Unknown | KeysState::NoFile => "A stick has keys for you",
            _ => "A stick has other keys",
        };
        let can_copy = self.copyable().is_some();
        let text = if can_copy {
            "Copy them to the disk that EvolOS runs from, and you can use them."
        } else {
            "You can copy them as soon as the model is loaded."
        };
        flow.add(|at| scene.alert(at, Tone::Info, title, text));
        let action = can_copy.then_some(Action::CopyKeys);
        let copy = Button::new(action, COPY, Look::Outlined);
        flow.near(|at| scene.buttons(at, &[copy]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Section,
        state::tests::{SIZES, Screen},
    };
    use evolos_protocol::{
        KeysEvent, LibraryEvent, ModelState,
        SettingsEvent::{KeysCopied, OtherKeys as Found},
        keys,
    };

    fn screen() -> Screen {
        let mut screen = Screen::full();
        screen.setup.settings(Found(Some(4)));
        screen.open(Section::Model);
        screen.setup.take_effects();
        screen
    }

    fn agreed() -> Screen {
        let mut screen = screen();
        screen.click(Action::CopyKeys);
        screen.click(Action::Agree);
        let request = SettingsRequest::CopyKeys { disk: 4 };
        assert_eq!(screen.setup.take_effects(), [Effect::Settings(request)]);
        screen
    }

    #[test]
    fn only_a_clear_yes_copies_the_keys() {
        let mut nobody = Screen::full();
        nobody.open(Section::Model);
        assert!(!nobody.is_shown(Action::CopyKeys));

        let mut screen = screen();
        for key in [keys::ENTER, keys::ESCAPE] {
            screen.click(Action::CopyKeys);
            assert_eq!(screen.setup.focus, Some(Action::Cancel));
            screen.press(key);
            assert_eq!(screen.setup.question, None);
        }
        assert_eq!(screen.setup.take_effects(), []);

        let mut screen = agreed();
        assert!(!screen.is_shown(Action::CopyKeys));
        screen.setup.act(Action::CopyKeys);
        screen.setup.act(Action::Agree);
        assert_eq!(screen.setup.take_effects(), [], "once is enough");
    }

    #[test]
    fn the_question_says_whether_keys_are_lost() {
        let mut screen = screen();
        for (state, is_lost) in [
            (KeysState::NoFile, false),
            (KeysState::Locked, true),
            (KeysState::Open, true),
        ] {
            screen.setup.keys(KeysEvent::State(state));
            let text = screen.setup.keys_question();
            assert_eq!(text.contains("bring the old one back"), is_lost, "{text}");
            assert!(screen.is_shown(Action::CopyKeys));
        }
    }

    #[test]
    fn another_stick_needs_a_new_question() {
        for event in [Found(None), Found(Some(5))] {
            let mut screen = screen();
            screen.click(Action::CopyKeys);
            screen.setup.settings(event);
            assert_eq!(screen.setup.question, None);
            screen.setup.copy_keys(4);
            assert_eq!(screen.setup.take_effects(), []);
        }
        let mut screen = screen();
        screen.click(Action::CopyKeys);
        screen.setup.settings_connected();
        assert_eq!(screen.setup.question, None);
        assert!(!screen.is_shown(Action::CopyKeys));
    }

    #[test]
    fn a_model_is_loaded_first() {
        let mut screen = screen();
        screen.click(Action::CopyKeys);
        let id = "large".into();
        let state = ModelState::Loading { done: 1 };
        screen.setup.library(LibraryEvent::State { id, state });
        assert_eq!(screen.setup.question, None);
        assert!(!screen.is_shown(Action::CopyKeys));
    }

    #[test]
    fn the_view_says_how_it_ended() {
        for events in [
            [KeysCopied(true), Found(None)],
            [Found(None), KeysCopied(true)],
        ] {
            let mut screen = agreed();
            for event in events {
                screen.setup.settings(event);
                assert!(!screen.is_shown(Action::CopyKeys));
            }
            assert_eq!(screen.setup.other_keys.copy, Copy::Done);
            for size in SIZES {
                screen.size = size;
                screen.draw();
            }
            screen.open(Section::Model);
            assert_eq!(screen.setup.other_keys, OtherKeys::default());
        }

        let mut screen = agreed();
        screen.setup.settings(KeysCopied(false));
        assert_eq!(screen.setup.other_keys.copy, Copy::Failed);
        screen.click(Action::CopyKeys);
        screen.click(Action::Agree);
        assert_eq!(screen.setup.take_effects().len(), 1, "it can be repeated");
        screen.setup.settings_connected();
        assert_eq!(screen.setup.other_keys.copy, Copy::Failed);
    }

    #[test]
    fn an_open_setup_keeps_what_runs() {
        let mut screen = agreed();
        screen.open(Section::Model);
        assert_eq!(screen.setup.other_keys.copy, Copy::Runs);
        screen.setup.settings(Found(Some(4)));
        assert_eq!(screen.setup.other_keys.copy, Copy::Runs);
    }
}
