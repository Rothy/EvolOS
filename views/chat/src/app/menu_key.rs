//! The Windows key and the Command key open the menu, and lead back to where the
//! person was.

use super::{Action, App, View};
use alloc::vec::Vec;
use evolos_elements::flow::Stop;
use evolos_protocol::{Key, keys};

/// Where the person was when they pressed the key.
#[derive(Clone, Copy)]
pub(crate) struct Before {
    view: View,
    before_setup: View,
    focus: Option<Action>,
    is_full: bool,
}

impl App {
    /// Whether this key was for the menu.
    pub(crate) fn key_of_menu(&mut self, key: Key) -> bool {
        match key.usage {
            keys::MENU => self.toggle_menu(),
            keys::LEFT | keys::RIGHT | keys::UP | keys::DOWN if self.is_in_menu() => {
                self.step_in_menu(key.usage);
            }
            _ => return false,
        }
        true
    }

    fn toggle_menu(&mut self) {
        // Something waits for an answer, or the first start is not over.
        let is_first_start = self.view == View::Setup && !self.setup.is_finished;
        if self.question.is_some() || self.dialog_of_view().is_some() || is_first_start {
            return;
        }
        if self.shown.is_some() {
            return self.close_menu();
        }
        let before = Before {
            view: self.view,
            before_setup: self.before_setup,
            focus: self.focus,
            is_full: self.line.is_full,
        };
        self.act(Action::ShowViews);
        self.before_menu = Some(before);
    }

    pub(crate) fn close_menu(&mut self) {
        self.shown = None;
        self.focus = None;
        let Some(before) = self.before_menu.take() else {
            return;
        };
        if before.view != self.view {
            self.lead_back(before.view);
            self.before_setup = before.before_setup;
        }
        self.line.is_full = before.is_full;
        self.focus = before.focus;
    }

    fn is_in_menu(&self) -> bool {
        let is_open = self.shown.is_some() && self.question.is_none();
        is_open && self.focus.is_some_and(super::input::is_in_menu)
    }

    /// The menu has rows of icons, so all four arrows lead somewhere.
    fn step_in_menu(&mut self, usage: u8) {
        let mut rows: Vec<Vec<Stop<Action>>> = Vec::new();
        for stop in &self.stops {
            if !super::input::is_in_menu(stop.action) {
                continue;
            }
            match rows.last_mut() {
                Some(row) if row.last().is_some_and(|last| last.area.x < stop.area.x) => {
                    row.push(*stop);
                }
                _ => rows.push([*stop].into()),
            }
        }
        let has_focus = |stop: &Stop<Action>| Some(stop.action) == self.focus;
        let place = rows.iter().enumerate().find_map(|(row, stops)| {
            let column = stops.iter().position(has_focus)?;
            Some((row, column))
        });
        let Some((row, column)) = place else {
            return;
        };
        let next = match usage {
            keys::LEFT => column.checked_sub(1).map(|column| (row, column)),
            keys::RIGHT => Some((row, column + 1)),
            keys::UP => row.checked_sub(1).map(|row| (row, column)),
            _ => Some((row + 1, column)),
        };
        let stop = next.and_then(|(to, column)| {
            let stops = rows.get(to)?;
            // A row can be shorter than the one before.
            let last = if to == row { column } else { stops.len() - 1 };
            stops.get(column.min(last)).copied()
        });
        if let Some(stop) = stop {
            self.focus = Some(stop.action);
            self.show_in_menus(&stop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::super::{Effect, Question};
    use super::*;
    use evolos_actions::Call;
    use evolos_protocol::WindowEvent;
    use evolos_setup::Section;

    fn is_open(app: &mut App) -> bool {
        is_shown(app, Action::OpenChat)
    }

    #[test]
    fn it_opens_the_menu_and_closes_it() {
        let mut app = started();
        write(&mut app, "hello");
        for close in [keys::MENU, keys::ESCAPE] {
            press(&mut app, keys::MENU);
            assert!(is_open(&mut app));
            assert_eq!(app.focus, Some(Action::OpenChat));
            press(&mut app, close);
            assert!(!is_open(&mut app));
            assert_eq!((app.view, app.focus), (View::Chat, None));
        }
        write(&mut app, " you");
        assert_eq!(app.editor.text(), "hello you", "the text is where it was");
    }

    #[test]
    fn the_focus_goes_back_to_where_it_was() {
        let mut app = started();
        while app.focus != Some(Action::NewChat) {
            press(&mut app, keys::TAB);
        }
        press(&mut app, keys::MENU);
        assert_ne!(app.focus, Some(Action::NewChat));
        press(&mut app, keys::MENU);
        assert_eq!(app.focus, Some(Action::NewChat));
    }

    #[test]
    fn a_view_of_evolos_comes_back_as_it_was() {
        let mut app = started();
        app.setup.is_finished = true;
        app.act(Action::OpenTasks);
        app.open(Section::Power);
        press(&mut app, keys::RIGHT);
        press(&mut app, keys::RIGHT);
        assert_eq!(app.before_setup, View::Tasks);
        press(&mut app, keys::MENU);
        assert!(is_open(&mut app));
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.view, View::Setup);
        assert_eq!(app.setup.section(), Section::Power);
        assert_eq!(app.before_setup, View::Tasks);
        press(&mut app, keys::ENTER);
        let restart = Some(Question::Call(Call::Restart));
        assert_eq!(app.question, restart, "the focus is where it was");
        press(&mut app, keys::ESCAPE);
        // The chat is one of the choices, and leads nowhere else.
        press(&mut app, keys::MENU);
        press(&mut app, keys::ENTER);
        assert_eq!((app.view, app.shown), (View::Chat, None));
    }

    #[test]
    fn the_arrows_lead_to_every_view() {
        let mut app = started();
        press(&mut app, keys::MENU);
        press(&mut app, keys::LEFT);
        press(&mut app, keys::UP);
        assert_eq!(app.focus, Some(Action::OpenChat), "it is the first one");
        press(&mut app, keys::DOWN);
        assert_eq!(app.focus, Some(Action::OpenUpcycling), "it is below");
        press(&mut app, keys::DOWN);
        let first = app.focus;
        assert_ne!(first, Some(Action::OpenUpcycling));
        press(&mut app, keys::RIGHT);
        assert_ne!(app.focus, first);
        press(&mut app, keys::LEFT);
        assert_eq!(app.focus, first);
        press(&mut app, keys::UP);
        press(&mut app, keys::UP);
        assert_eq!(app.focus, Some(Action::OpenChat));
        for _ in 0..9 {
            press(&mut app, keys::DOWN);
        }
        for _ in 0..9 {
            press(&mut app, keys::RIGHT);
        }
        assert_eq!(
            app.focus,
            Some(Action::OpenAutomation),
            "it is the last one"
        );
        press(&mut app, keys::ENTER);
        assert_eq!(app.view, View::Automation);
    }

    #[test]
    fn a_question_has_to_be_answered_first() {
        let mut app = started();
        app.request(Call::Restart, false);
        assert!(app.question.is_some());
        press(&mut app, keys::MENU);
        assert_eq!(app.shown, None);
        assert_eq!(app.question, Some(Question::Call(Call::Restart)));
        assert_eq!(app.take_effects(), Vec::<Effect>::new());
    }

    #[test]
    fn the_first_start_goes_on() {
        let mut app = started();
        app.setup.is_finished = false;
        app.open(Section::Keyboard);
        press(&mut app, keys::MENU);
        assert_eq!((app.view, app.shown), (View::Setup, None));
    }

    #[test]
    fn a_menu_that_the_mouse_opened_leads_nowhere_else() {
        let mut app = started();
        press(&mut app, keys::MENU);
        press(&mut app, keys::MENU);
        app.setup.is_finished = true;
        click(&mut app, Action::ToggleCells);
        press(&mut app, keys::MENU);
        assert_eq!((app.view, app.shown, app.focus), (View::Chat, None, None));
        app.window(WindowEvent::Surface {
            width: 800,
            height: 600,
        });
        press(&mut app, keys::MENU);
        assert!(is_open(&mut app));
    }
}
