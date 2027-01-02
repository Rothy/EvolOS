//! What happens around a part of EvolOS that is not installed: nothing leads to it, what
//! needs it offers to install it, and whoever agrees gets what they asked for.
//! See docs/adr/0080-parts-that-come-when-needed.md

use evolos_protocol::SystemPart;

use crate::app::{Action, App, Question, View};

/// The part that the action needs.
const fn part_of(action: Action) -> Option<SystemPart> {
    Some(match action {
        Action::OpenMusic => SystemPart::Music,
        Action::OpenTasks => SystemPart::Tasks,
        Action::OpenDevices => SystemPart::Devices,
        Action::OpenAutomation
        | Action::OpenNow
        | Action::OpenRooms(_)
        | Action::OpenThings
        | Action::ShowAlert => SystemPart::Automation,
        Action::OpenUpcycling => SystemPart::Upcycling,
        _ => return None,
    })
}

const fn part_of_view(view: View) -> Option<SystemPart> {
    Some(match view {
        View::Music => SystemPart::Music,
        View::Tasks => SystemPart::Tasks,
        View::Devices => SystemPart::Devices,
        View::Automation => SystemPart::Automation,
        View::Analysis => SystemPart::Upcycling,
        View::Workshop => SystemPart::Workshop,
        View::Chat | View::Setup | View::Made(_) => return None,
    })
}

impl App {
    /// Whether the menu leads to it.
    pub(crate) fn has_part_for(&self, action: Action) -> bool {
        self.missing_part(action).is_none()
    }

    pub(crate) fn missing_part(&self, action: Action) -> Option<SystemPart> {
        part_of(action).filter(|part| !self.setup.has_part(*part))
    }

    pub(crate) fn is_view_missing(&self, view: View) -> bool {
        part_of_view(view).is_some_and(|part| !self.setup.has_part(part))
    }

    /// Asks whether to install the part, and remembers what to do after the yes.
    pub(crate) fn offer_part(&mut self, part: SystemPart, wanted: Action) {
        self.wanted_part = Some(wanted);
        self.question = Some(Question::Part(part));
        self.focus = Some(Action::Cancel);
    }

    pub(crate) fn agree_to_part(&mut self, part: SystemPart) {
        self.question = None;
        self.focus = None;
        self.setup.set_part(part, true);
        if let Some(wanted) = self.wanted_part.take() {
            self.act(wanted);
        }
    }

    /// The manager ends its cells.
    pub(crate) fn leave_part(&mut self, part: SystemPart) {
        // The only one that has something in this program to forget. The next part adds
        // its view here.
        if part == SystemPart::Music {
            self.player.removed();
        }
        if self.is_view_missing(self.view) {
            self.show(View::Chat);
        }
    }
}

#[cfg(test)]
mod tests {
    use evolos_protocol::{SettingsEvent, SettingsRequest, keys};
    use evolos_setup::{Action as Change, Effect as Request, Section};
    use std::vec::Vec;

    use super::*;
    use crate::{
        app::{Effect, tests::*},
        music::tests::play_music,
        share::tests::shows,
    };

    const MUSIC: SystemPart = SystemPart::Music;

    /// Nothing was saved before.
    fn fresh() -> App {
        let mut app = started();
        app.settings(SettingsEvent::AllSent);
        app.take_effects();
        app.show(View::Chat);
        app
    }

    fn told(app: &mut App) -> Vec<bool> {
        let effects = app.take_effects().into_iter();
        let told = effects.filter_map(|effect| match effect {
            Effect::Setup(Request::Part(part, is_here)) if part == MUSIC => Some(is_here),
            _ => None,
        });
        told.collect()
    }

    fn is_in_menu(app: &mut App, action: Action) -> bool {
        app.shown = None;
        app.act(Action::ToggleCells);
        app.view();
        let is_there = app.hits.iter().any(|(_, hit)| *hit == action);
        app.act(Action::ClosePanel);
        is_there
    }

    #[test]
    fn the_manager_hears_what_was_saved_and_once() {
        let mut app = started();
        assert_eq!(
            told(&mut app),
            [false; 0],
            "not before the settings are here"
        );
        app.settings(SettingsEvent::AllSent);
        assert_eq!(told(&mut app), [false]);
        assert_eq!(told(&mut app), [false; 0]);
        let mut old = started();
        old.settings(SettingsEvent::Value {
            name: "setup".into(),
            value: "finished".into(),
        });
        old.settings(SettingsEvent::AllSent);
        assert_eq!(told(&mut old), [true]);
        assert!(is_in_menu(&mut old, Action::OpenMusic));
    }

    #[test]
    fn the_menu_leads_only_to_what_is_installed() {
        let mut app = fresh();
        assert!(!is_in_menu(&mut app, Action::OpenMusic));
        for other in [
            Action::OpenTasks,
            Action::OpenDevices,
            Action::OpenUpcycling,
        ] {
            assert!(is_in_menu(&mut app, other), "{other:?}");
        }
        app.setup.set_part(MUSIC, true);
        app.take_effects();
        assert!(is_in_menu(&mut app, Action::OpenMusic));
    }

    #[test]
    fn a_wish_for_music_offers_the_player_and_then_opens_it() {
        for text in ["play music\n", "show my music\n"] {
            let mut app = fresh();
            write(&mut app, text);
            assert_eq!(app.question, Some(Question::Part(MUSIC)), "{text}");
            assert_eq!(app.view, View::Chat);
            assert!(shows(&mut app, "Install Music?"));
            assert!(app.editor.is_blank());
            assert_eq!(app.focus, Some(Action::Cancel));
            assert_eq!(told(&mut app), [false; 0], "nobody has agreed");
            click(&mut app, Action::Agree);
            assert_eq!((app.question, app.view), (None, View::Music));
            let effects = app.take_effects();
            let part = "part.music".into();
            let value = "installed".into();
            let saved = SettingsRequest::Set { name: part, value };
            assert!(effects.contains(&Effect::Setup(Request::Settings(saved))));
            assert!(effects.contains(&Effect::Setup(Request::Part(MUSIC, true))));
            app.act(Action::OpenChat);
            write(&mut app, text);
            assert_eq!((app.question, app.view), (None, View::Music), "it stays");
        }
    }

    #[test]
    fn a_no_installs_nothing() {
        let mut app = fresh();
        for leave in [keys::ENTER, keys::ESCAPE] {
            write(&mut app, "play music\n");
            press(&mut app, leave);
            assert_eq!((app.question, app.view), (None, View::Chat));
            assert_eq!(app.wanted_part, None);
            assert_eq!(told(&mut app), [false; 0]);
        }
    }

    /// There is no music that could pause, so it is a question for the model.
    #[test]
    fn a_word_about_music_that_plays_offers_nothing() {
        let mut app = fresh();
        for text in ["pause the music\n", "next song\n", "play chess\n"] {
            write(&mut app, text);
            assert_eq!(app.question, None, "{text}");
        }
    }

    #[test]
    fn removing_ends_the_music_and_leaves_its_view() {
        let mut app = started();
        play_music(&mut app);
        app.settings(SettingsEvent::Value {
            name: "part.music".into(),
            value: "installed".into(),
        });
        app.settings(SettingsEvent::AllSent);
        app.take_effects();
        assert!(app.player.plays(), "it goes on");
        app.act(Action::Open(Section::Parts));
        app.change(Change::Part(MUSIC));
        assert!(app.player.plays(), "nobody has agreed");
        app.change(Change::Agree);
        assert_eq!(told(&mut app), [false]);
        assert!(!app.player.plays());
        assert_eq!(app.view, View::Setup, "the person stays where they are");
        assert!(!is_in_menu(&mut app, Action::OpenMusic));
        // Installed again, it finds the music without a restart.
        app.setup.set_part(MUSIC, true);
        app.take_effects();
        app.act(Action::OpenMusic);
        let effects = app.take_effects();
        assert!(
            matches!(effects[..], [Effect::OwnFiles(_), ..]),
            "{effects:?}"
        );
    }

    /// The settings come late, and a person was faster.
    #[test]
    fn nobody_stays_in_a_view_that_is_not_there() {
        let mut app = started();
        app.act(Action::OpenMusic);
        app.settings(SettingsEvent::AllSent);
        app.take_effects();
        assert_eq!(app.view, View::Chat);
        app.show(View::Music);
        assert_eq!(app.view, View::Chat);
    }

    #[test]
    fn the_section_is_reached_by_its_name() {
        for text in ["install\n", "parts\n", "show parts\n"] {
            let mut app = fresh();
            write(&mut app, text);
            assert_eq!(app.view, View::Setup, "{text}");
            assert_eq!(app.setup.section(), Section::Parts, "{text}");
        }
        let mut app = fresh();
        write(&mut app, "install evolos\n");
        assert_eq!(app.setup.section(), Section::Place);
    }
}
