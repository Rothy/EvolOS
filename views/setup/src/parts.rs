//! The parts of EvolOS that not every PC needs: which of them are here, and the section
//! that installs and removes them. Not the installation of EvolOS on a disk, which is in
//! `install.rs`.
//! See docs/adr/0080-parts-that-come-when-needed.md

use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use evolos_elements::{
    content::Tone,
    flow::Flow,
    scene::{Button, Look, Scene},
};
use evolos_protocol::SystemPart;
use evolos_system_parts::{Choice, about, choices};

use crate::{Action, Effect, Setup, size, state::Question};

const ABOUT: &str = "EvolOS starts small. Add the parts that you need here, and remove them \
                     again whenever you like.";
/// "Install" alone could mean this too.
const NOT_A_DISK: &str = "To install EvolOS itself on a disk of this PC, open Runs from.";
const NOTHING: &str = "Nothing added";
/// Smaller files would be "0 MB".
const LEAST: u64 = 1_000_000;

#[derive(Default)]
pub(crate) struct Parts {
    /// What a person chose, now or before an earlier start.
    chosen: BTreeMap<SystemPart, bool>,
    /// Something was saved before this start.
    was_used: bool,
    /// Everything that was saved is here.
    is_known: bool,
    bytes: BTreeMap<SystemPart, u64>,
    /// What the manager knows from this program.
    told: BTreeMap<SystemPart, bool>,
}

impl Parts {
    /// `None` until the settings are here. An EvolOS that was used before there was a
    /// choice had all parts and keeps them. A new one starts without them.
    fn is_here(&self, part: SystemPart) -> Option<bool> {
        if about(part).choice.is_none() {
            return Some(true);
        }
        let chosen = self.chosen.get(&part).copied();
        chosen.or_else(|| self.is_known.then_some(self.was_used))
    }

    pub fn restore(&mut self, part: SystemPart, is_here: bool) {
        self.chosen.insert(part, is_here);
    }

    pub fn was_used(&mut self) {
        self.was_used = true;
    }

    pub fn is_known(&mut self) {
        self.is_known = true;
    }

    /// The names of those that somebody can remove here.
    fn summary(&self) -> String {
        let here = choices().filter(|(about, _)| self.is_here(about.part) == Some(true));
        let names: Vec<_> = here.map(|(about, _)| about.name).collect();
        match names.is_empty() {
            true => NOTHING.into(),
            false => names.join(", "),
        }
    }

    fn size(&self, part: SystemPart) -> String {
        match self.bytes.get(&part).copied().unwrap_or(0) {
            0 => String::new(),
            1..LEAST => "Less than 1 MB".into(),
            bytes => size(bytes),
        }
    }
}

impl Setup {
    /// Whether the part can be used. Until the settings are here, nobody hears that it
    /// is missing.
    pub fn has_part(&self, part: SystemPart) -> bool {
        self.parts.is_here(part) != Some(false)
    }

    /// Whether a button installs or removes it now.
    pub(crate) fn part_is_here(&self, part: SystemPart) -> Option<bool> {
        self.parts.is_here(part)
    }

    pub fn part_size(&mut self, part: SystemPart, bytes: u64) {
        self.parts.bytes.insert(part, bytes);
    }

    /// A person agreed to it.
    pub fn set_part(&mut self, part: SystemPart, is_here: bool) {
        if about(part).choice.is_some() {
            self.parts.chosen.insert(part, is_here);
            self.effects.extend(self.settings.part(part, is_here));
        }
    }

    /// Something is on the stick from now on. The next start has to know that this EvolOS
    /// began without the parts, and is not one from before there was a choice. This waits
    /// for the stick, because one that comes late can still say something else.
    pub(crate) fn save_new_parts(&mut self) {
        if !self.parts.is_known || self.parts.was_used {
            return;
        }
        for (about, _) in choices() {
            if !self.parts.chosen.contains_key(&about.part) {
                self.set_part(about.part, false);
            }
        }
    }

    pub(crate) fn tell_parts(&mut self) {
        for (about, _) in choices() {
            let part = about.part;
            let Some(is_here) = self.parts.is_here(part) else {
                continue;
            };
            if self.parts.told.insert(part, is_here) != Some(is_here) {
                self.effects.push(Effect::Part(part, is_here));
            }
        }
    }

    pub(crate) fn ask_about_part(&mut self, part: SystemPart) {
        if about(part).choice.is_some()
            && let Some(is_here) = self.parts.is_here(part)
        {
            self.ask(Question::Part(part, !is_here));
        }
    }

    pub(crate) fn agree_to_part(&mut self, part: SystemPart, is_here: bool) {
        self.set_part(part, is_here);
        self.focus = Some(Action::Part(part));
    }

    pub(crate) fn parts_summary(&self) -> String {
        self.parts.summary()
    }

    pub(crate) fn draw_parts(&self, scene: &mut Scene<Action>, flow: &mut Flow) {
        flow.add(|at| scene.body(at, ABOUT));
        for (about, choice) in choices() {
            let is_here = self.parts.is_here(about.part);
            flow.apart(|at| {
                let mut flow = Flow::new(at);
                flow.add(|at| scene.heading(at, 3, about.name));
                flow.near(|at| scene.body(at, choice.sentence));
                let size = self.parts.size(about.part);
                let state = match is_here {
                    Some(true) => "On this PC",
                    Some(false) => "Not on this PC",
                    None => "The settings are not read yet",
                };
                let mut facts = Vec::from([("State", state)]);
                facts.extend((!size.is_empty()).then_some(("Size", size.as_str())));
                flow.near(|at| scene.facts(at, &facts));
                if let Some(is_here) = is_here {
                    let (label, look) = match is_here {
                        true => ("Remove", Look::Outlined),
                        false => ("Install", Look::Strong),
                    };
                    let button = Button::new(Some(Action::Part(about.part)), label, look);
                    flow.near(|at| scene.buttons(at, &[button]));
                }
                flow.height()
            });
        }
        flow.apart(|at| scene.alert(at, Tone::Info, "", NOT_A_DISK));
    }

    /// The title, the text and the button.
    pub(crate) fn part_question(
        &self,
        part: SystemPart,
        installs: bool,
    ) -> Option<(String, String, String, Look)> {
        let about = about(part);
        let choice = about.choice.as_ref()?;
        Some(match installs {
            true => (
                install_title(part),
                install_text(choice).into(),
                "Install".into(),
                Look::Strong,
            ),
            false => (
                format!("Remove {}?", about.name),
                format!("{} {}", choice.stops, choice.stays),
                "Remove".into(),
                Look::Danger,
            ),
        })
    }
}

/// The chat asks the same.
pub fn install_title(part: SystemPart) -> String {
    format!("Install {}?", about(part).name)
}

pub fn install_text(choice: &Choice) -> &'static str {
    choice.sentence
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Section, state::tests::Screen};
    use evolos_protocol::{Saving, SettingsEvent, SettingsRequest, keys};

    const MUSIC: SystemPart = SystemPart::Music;

    fn value(name: &str, value: &str) -> SettingsEvent {
        SettingsEvent::Value {
            name: name.into(),
            value: value.into(),
        }
    }

    fn saves(value: &str) -> Effect {
        Effect::Settings(SettingsRequest::Set {
            name: "part.music".into(),
            value: value.into(),
        })
    }

    fn after(events: &[SettingsEvent]) -> Setup {
        let mut setup = Setup::default();
        for event in events {
            setup.settings(event.clone());
        }
        setup
    }

    const ALL: SettingsEvent = SettingsEvent::AllSent;
    const DONE: SettingsEvent = SettingsEvent::Saving(Saving::Done);

    #[test]
    fn nobody_decides_before_the_settings_are_here() {
        let mut setup = after(&[]);
        assert_eq!(setup.take_effects(), []);
        setup.settings(value("keyboard", "german"));
        assert_eq!(setup.take_effects(), [], "more can follow");
        assert!(setup.has_part(MUSIC), "nobody says that it is missing");
    }

    #[test]
    fn a_new_evolos_starts_without_the_parts_and_an_old_one_keeps_them() {
        let mut new = after(&[ALL]);
        assert_eq!(new.take_effects(), [Effect::Part(MUSIC, false)]);
        assert!(!new.has_part(MUSIC));
        // A setting that only an older or a newer version knows counts too.
        for name in ["setup", "something.else"] {
            let mut old = after(&[value(name, "finished"), ALL]);
            assert_eq!(old.take_effects(), [Effect::Part(MUSIC, true)]);
            old.settings(DONE);
            assert_eq!(old.take_effects(), [], "a version on trial changes nothing");
        }
        for part in [SystemPart::Tasks, SystemPart::Devices] {
            assert!(new.has_part(part), "nobody can remove it yet");
            new.set_part(part, false);
            assert!(new.has_part(part) && new.take_effects().is_empty());
        }
    }

    /// Otherwise it would look like an old one at the next start.
    #[test]
    fn a_new_evolos_is_still_without_the_parts_after_a_restart() {
        let mut new = after(&[ALL]);
        new.take_effects();
        new.settings(DONE);
        assert_eq!(new.take_effects(), [saves("removed")]);
        new.settings(DONE);
        assert_eq!(new.take_effects(), []);
        let saved = [
            value("part.music", "removed"),
            value("setup", "finished"),
            ALL,
        ];
        let mut next = after(&saved);
        assert_eq!(next.take_effects(), [Effect::Part(MUSIC, false)]);
        let saved = [value("part.music", "installed"), ALL];
        assert_eq!(after(&saved).take_effects(), [Effect::Part(MUSIC, true)]);
    }

    /// The storage gives up after a while and says that there is nothing.
    #[test]
    fn a_stick_that_comes_late_still_counts() {
        let mut late = after(&[ALL]);
        late.take_effects();
        late.settings(value("setup", "finished"));
        late.settings(DONE);
        assert_eq!(late.take_effects(), [Effect::Part(MUSIC, true)]);
    }

    /// A new storage tells everything again, also what was only set since the start.
    #[test]
    fn what_was_set_since_the_start_makes_no_old_evolos() {
        let mut new = after(&[ALL]);
        new.act(Action::Finish);
        new.take_effects();
        new.settings_connected();
        new.settings(value("setup", "finished"));
        new.settings(ALL);
        assert!(!new.has_part(MUSIC));
    }

    #[test]
    fn a_part_is_installed_and_removed_after_a_question() {
        let mut screen = Screen::full();
        screen.open(Section::Parts);
        assert!(
            !screen.is_shown(Action::Part(MUSIC)),
            "the settings are missing"
        );
        screen.setup.settings(ALL);
        screen.setup.part_size(MUSIC, 900_000);
        screen.setup.take_effects();
        for (is_here, label, saved) in
            [(true, "Install", "installed"), (false, "Remove", "removed")]
        {
            screen.click(Action::Part(MUSIC));
            assert_eq!(screen.setup.question, Some(Question::Part(MUSIC, is_here)));
            assert!(screen.text().contains(&format!("{label} Music?")));
            screen.press(keys::ENTER);
            assert_eq!(
                screen.setup.question, None,
                "holding Enter must not confirm"
            );
            assert_eq!(screen.setup.take_effects(), []);
            screen.click(Action::Part(MUSIC));
            screen.click(Action::Agree);
            assert_eq!(screen.setup.focus, Some(Action::Part(MUSIC)));
            let expected = [saves(saved), Effect::Part(MUSIC, is_here)];
            assert_eq!(screen.setup.take_effects(), expected);
            assert_eq!(screen.setup.has_part(MUSIC), is_here);
        }
    }

    #[test]
    fn the_section_says_what_each_part_is_and_what_removing_does() {
        let mut screen = Screen::full();
        screen.setup.settings(ALL);
        screen.setup.part_size(MUSIC, 900_000);
        screen.open(Section::Parts);
        let text = screen.text();
        for part in [
            ABOUT,
            NOT_A_DISK,
            NOTHING,
            "Not on this PC",
            "Less than 1 MB",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
        for (about, choice) in choices() {
            assert!(text.contains(choice.sentence), "{text}");
            screen.setup.set_part(about.part, true);
            screen.click(Action::Part(about.part));
            let question = screen.text();
            for part in [choice.stops, choice.stays] {
                assert!(question.contains(part), "{question}");
            }
            screen.press(keys::ESCAPE);
        }
        screen.setup.part_size(MUSIC, 2_100_000);
        let text = screen.text();
        assert!(
            text.contains("On this PC") && text.contains("2 MB"),
            "{text}"
        );
    }
}
