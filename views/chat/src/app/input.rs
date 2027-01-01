//! What mouse and keyboard mean.

use super::{Action, App, View};
use core::time::Duration;
use evolos_elements::{
    editor::Edit,
    flow::{Scroll, Stop, is_at_end, next_stop},
    scene::hit_at,
};
use evolos_protocol::{Key, WindowEvent, keys};
use evolos_setup::keyboard;

use crate::hands::presses;

/// The real pointer is never there. A button that goes up here was no click.
pub(crate) const NOWHERE: (i32, i32) = (-1, -1);

/// Joins movements of the pointer, so that only the last place of many has to
/// be drawn. Never loses where a button went down or up.
#[derive(Default)]
pub struct Moves {
    waiting: Option<WindowEvent>,
    /// The state of the button in the last event that was let through.
    was_pressed: bool,
}

impl Moves {
    /// Returns what has to happen before this event.
    #[must_use]
    pub fn add(&mut self, event: WindowEvent) -> Option<WindowEvent> {
        if let Some(WindowEvent::Pointer { pressed: old, .. }) = self.waiting
            && let WindowEvent::Pointer { pressed: new, .. } = event
            && old == self.was_pressed
            && new == old
        {
            self.waiting = Some(event);
            return None;
        }
        let before = self.take();
        self.waiting = Some(event);
        before
    }

    pub fn take(&mut self) -> Option<WindowEvent> {
        let event = self.waiting.take();
        if let Some(WindowEvent::Pointer { pressed, .. }) = event {
            self.was_pressed = pressed;
        }
        event
    }
}

impl App {
    pub fn window(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Far {
                count,
                scene,
                moved,
                hand,
            } => self.far(count, scene, moved, hand),
            WindowEvent::Key(_) | WindowEvent::Pointer { .. } => {
                self.hand_here();
                self.key_or_pointer(event);
            }
            _ if self.unlocking(event) => {}
            WindowEvent::Wheel(_) if self.in_kiosk(event) => {}
            WindowEvent::Surface { width, height } => {
                self.resize((width as i32, height as i32));
                self.card_is_hidden();
            }
            WindowEvent::Devices { keyboard, .. } => self.keyboard = Some(keyboard),
            WindowEvent::Wheel(steps) if self.question.is_none() && self.is_over_line() => {
                if self.line.is_open {
                    self.scroll.wheel(steps);
                }
            }
            WindowEvent::Wheel(steps) if self.is_in_setup() => self.setup.wheel(steps),
            WindowEvent::Wheel(steps) if self.is_at_devices() => self.devices.wheel(steps),
            WindowEvent::Wheel(steps) if self.is_at_automation() => self.automation.wheel(steps),
            WindowEvent::Wheel(steps) if self.is_at_tasks() => self.tasks.wheel(steps),
            WindowEvent::Wheel(steps) if self.is_at_music() => self.player.wheel(steps),
            WindowEvent::Wheel(steps) if self.is_in_workshop() => self.workshop.wheel(steps),
            WindowEvent::Wheel(steps) if self.is_in_analysis() => self.analysis.wheel(steps),
            WindowEvent::Wheel(steps) if self.question.is_some() => {
                self.sharing.scroll.wheel(steps);
            }
            WindowEvent::Wheel(steps) => {
                let is_in =
                    |scroll: &Scroll| self.shown.is_some() && scroll.area.contains(self.pointer);
                match self.view {
                    _ if is_in(&self.panel_scroll) => self.panel_scroll.wheel(steps),
                    _ if is_in(&self.menu_scroll) => self.menu_scroll.wheel(steps),
                    View::Made(_) => _ = self.on_screen(|view| view.wheel(steps)),
                    _ => self.scroll.wheel(steps),
                }
            }
            WindowEvent::Shown => self.card_is_shown(),
        }
        self.open_sign_in();
    }

    fn key_or_pointer(&mut self, event: WindowEvent) {
        let (was_down, had_focus) = (self.button, self.focus_mark());
        if !self.is_for_bar(event) && !self.unlocking(event) && !self.in_kiosk(event) {
            match event {
                WindowEvent::Key(key) => self.key(key),
                WindowEvent::Pointer { x, y, pressed } => {
                    self.point((x as i32, y as i32), pressed);
                }
                _ => {}
            }
        }
        // A movement chooses nothing, and neither does a letter or a key that only scrolls.
        let is_used = match event {
            WindowEvent::Key(key) => presses(key),
            _ => self.button != was_down,
        };
        if is_used || self.focus_mark() != had_focus {
            self.has_chosen();
        }
    }

    /// How much earlier than now the next keys and clicks can have happened,
    /// because this program was busy.
    pub fn set_late(&mut self, late: Duration) {
        self.late = late;
    }

    /// A click that goes on while a card comes or goes means nothing any more: it
    /// began on something else than what is there now.
    pub(super) fn watch_click(&mut self) {
        if self.began_on != self.question {
            self.spend_click();
        }
    }

    /// Whether nothing comes of the button that is down.
    pub(crate) fn is_click_spent(&self) -> bool {
        self.button && self.is_spent
    }

    /// Nothing comes of the button that is down.
    pub(crate) fn spend_click(&mut self) {
        if !self.button || self.is_spent {
            return;
        }
        self.is_spent = true;
        self.pressed = None;
        if let View::Made(_) = self.view {
            // It has to hear this also below a card.
            if let Some(open) = self.open.last_mut() {
                open.content.point(NOWHERE, false);
            }
        } else {
            self.point_in_view(NOWHERE, false);
        }
    }

    /// The pointer is at a place that no view hears of.
    pub(crate) fn leave_with_pointer(&mut self) {
        if !self.unlock.is_open() {
            self.point(NOWHERE, false);
        }
    }

    fn point(&mut self, place: (i32, i32), button: bool) {
        self.watch_click();
        self.pointer = place;
        self.peek();
        let above = hit_at(&self.hits, place);
        if button && !self.button {
            self.notices();
            self.is_in_view = above.is_none();
            self.began_on = self.question;
            // The person still saw another picture.
            self.is_spent = self.drawn_question != self.question && !self.is_from_afar();
            self.is_spent |= self.question.is_none() && self.is_wifi_dialog_new();
            if self.is_in_view && self.view != View::Chat {
                self.focus = None;
                self.hint = None;
            }
        }
        let is_held = (button || self.button) && self.is_in_view;
        let in_view = if above.is_none() || is_held {
            place
        } else {
            NOWHERE
        };
        if self.question.is_none() && !self.is_spent {
            self.point_in_view(in_view, button);
        }
        let hit = above.filter(|&action| action != Action::Nothing);
        self.hover = hit;
        if button && !self.button {
            let changes_something = |action| {
                matches!(
                    action,
                    Action::Agree | Action::AskHere | Action::AllowNothing
                )
            };
            // The card for a new device comes while somebody does something else, so nothing
            // on it counts too early.
            let is_of_device = self.question == Some(super::Question::Device);
            let is_early =
                |action| (is_of_device || changes_something(action)) && self.is_card_new();
            self.pressed = hit.filter(|&action| !self.is_spent && !is_early(action));
            if hit.is_some() {
                self.leave_focus();
            }
        }
        if !button
            && self.button
            && let Some(action) = self.pressed.take()
            && hit == Some(action)
        {
            self.focus = None;
            self.press(action);
            if action == Action::ToggleCells {
                self.focus = None;
            }
        }
        self.button = button;
        self.is_spent &= button;
    }

    fn point_in_view(&mut self, place: (i32, i32), button: bool) {
        match self.view {
            View::Chat => {}
            View::Setup => {
                if let Some(change) = self.setup.point(&mut self.fonts, place, button) {
                    self.change(change);
                }
            }
            View::Devices => {
                if let Some(change) = self.devices.point(&mut self.fonts, place, button) {
                    self.change_device(change);
                }
            }
            View::Automation => {
                if let Some(change) = self.automation.point(&mut self.fonts, place, button) {
                    self.change_thing(change);
                }
            }
            View::Tasks => {
                if let Some(change) = self.tasks.point(place, button) {
                    self.change_task(change);
                }
            }
            View::Music => {
                if let Some(change) = self.player.point(&mut self.fonts, place, button) {
                    self.change_music(change);
                }
            }
            View::Workshop => {
                if let Some(change) = self.workshop.point(&mut self.fonts, place, button) {
                    self.change_workshop(change);
                }
            }
            View::Analysis => {
                if let Some(change) = self.analysis.point(place, button) {
                    self.change_analysis(change);
                }
            }
            View::Made(_) => {
                if self.on_screen(|view| view.point(place, button)) == Some(true) {
                    self.focus = None;
                }
            }
        }
    }

    /// Whoever sends something from the line may want to write more.
    pub(crate) fn press(&mut self, action: Action) {
        let view = self.view;
        self.has_shown_plan();
        self.act(action);
        if self.has_shown_plan() {
            return;
        }
        let is_elsewhere = !matches!(self.focus, None | Some(Action::Send | Action::Write));
        if action == Action::Send && self.view == view && self.has_line() && !is_elsewhere {
            self.focus = self.field();
        }
    }

    fn key(&mut self, key: Key) {
        if self.writes_on_without_card() {
            return;
        }
        if self.leads_back(key) || self.goes_there(key) {
            return;
        }
        if self.key_of_menu(key) || self.question.is_none() && self.key_of_line(key) {
            return;
        }
        if self.is_around_view() {
            return self.key_around(key);
        }
        if self.is_at_devices() && self.moves_too_early(key) {
            return;
        }
        if key.usage == keys::TAB && self.is_in_system_view() {
            return self.move_focus_around(!key.shift);
        }
        let layout = self.layout();
        if self.is_in_setup() {
            if let Some(change) = self.setup.key(&mut self.fonts, key, layout) {
                self.change(change);
            }
            return;
        }
        if self.is_at_devices() {
            if let Some(change) = self.devices.key(&mut self.fonts, key, layout) {
                self.change_device(change);
            }
            return;
        }
        if self.is_at_automation() {
            if self.automation.leaves_letters() && self.is_letter(key) {
                // What shall happen is written in the line.
                self.leave_focus();
                self.focus = self.field();
                self.edit(key);
            } else if let Some(change) = self.automation.key(&mut self.fonts, key, layout) {
                self.change_thing(change);
            }
            return;
        }
        if self.is_at_tasks() {
            if let Some(change) = self.tasks.key(key) {
                self.change_task(change);
            }
            return;
        }
        if self.is_at_music() {
            if let Some(change) = self.player.key(&mut self.fonts, key, layout) {
                self.change_music(change);
            }
            return;
        }
        if self.is_in_workshop() {
            if let Some(change) = self.workshop.key(&mut self.fonts, key, layout) {
                self.change_workshop(change);
            }
            return;
        }
        if self.is_in_analysis() {
            if let Some(change) = self.analysis.key(key) {
                self.change_analysis(change);
            } else if self.is_letter(key) {
                // The view asks for words, so nobody has to look for the field.
                self.leave_focus();
                self.focus = self.field();
                self.edit(key);
            }
            return;
        }
        if self.is_on_screen() {
            self.key_on_screen(key);
            return;
        }
        if self.key_on_card(key) {
            return;
        }
        match key.usage {
            keys::ESCAPE => self.escape(),
            // Else a key for the list leads to the button that agrees.
            keys::TAB | keys::LEFT | keys::RIGHT if self.is_card_new() => {}
            keys::TAB => self.move_focus(!key.shift),
            keys::LEFT | keys::RIGHT if self.question.is_some() => {
                self.move_focus(key.usage == keys::RIGHT);
            }
            keys::PAGE_UP | keys::PAGE_DOWN => {
                let scroll = if self.question.is_some() {
                    &mut self.sharing.scroll
                } else if let Some(scroll) = self.scroll_of_menus() {
                    scroll
                } else {
                    &mut self.scroll
                };
                scroll.page(key.usage == keys::PAGE_DOWN);
            }
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE if self.focus.is_some() => {
                let action = self.focus.unwrap_or(Action::Nothing);
                self.act(action);
            }
            _ if self.question.is_some() || self.is_covered() => {}
            _ => {
                self.focus = None;
                self.edit(key);
            }
        }
    }

    /// The page keys move the menu with the focus, or the cells.
    pub(crate) fn scroll_of_menus(&mut self) -> Option<&mut Scroll> {
        self.shown?;
        let is_in_views = self.focus.is_some_and(is_in_menu);
        let scrolls = [&mut self.menu_scroll, &mut self.panel_scroll];
        let scroll = scrolls.into_iter().nth(usize::from(!is_in_views))?;
        (scroll.limit > 0).then_some(scroll)
    }

    pub(crate) fn show_in_menus(&mut self, stop: &Stop<Action>) {
        if is_in_menu(stop.action) {
            self.menu_scroll.show(stop);
        } else {
            self.panel_scroll.show(stop);
        }
    }

    pub(crate) fn escape(&mut self) {
        if self.question == Some(super::Question::Share) && self.leave_page() {
            return;
        }
        if self.question.is_some() {
            self.act(Action::Cancel);
        } else if self.shown.is_some() {
            self.act(Action::ClosePanel);
        } else if self.line.changes {
            self.line.changes = false;
        } else if self.focus.is_some() {
            self.focus = None;
        } else if self.line.is_full {
            self.toggle_full();
        } else if matches!(self.view, View::Made(_)) {
            self.act(Action::BackToChat);
        } else if self.builds {
            self.builds = false;
        } else if self.is_answering() {
            self.act(Action::Stop);
        }
    }

    pub(crate) fn move_focus(&mut self, forward: bool) {
        let is_at_end = !self.stops.is_empty() && is_at_end(&self.stops, self.focus, forward);
        let has_field = self.question.is_none() && !self.is_covered();
        if is_at_end && has_field {
            self.focus = None;
        } else if let Some(stop) = next_stop(&self.stops, self.focus, forward) {
            self.focus = Some(stop.action);
            if self.question.is_some() {
                self.sharing.scroll.show(&stop);
            } else {
                self.show_in_menus(&stop);
                self.scroll.show(&stop);
            }
        }
    }

    fn is_letter(&self, key: Key) -> bool {
        let edit = keyboard::edit(self.layout(), key);
        key.usage != keys::SPACE && matches!(edit, Some(Edit::Insert(_)))
    }

    pub(crate) fn edit(&mut self, key: Key) {
        self.hint = None;
        self.sends_when_ready = false;
        const N: u8 = keys::A + 13;
        let shortcut = key.control && !key.alt && !key.alt_graph;
        let edit = match key.usage {
            keys::ENTER | keys::KEYPAD_ENTER if !key.shift => return self.press(Action::Send),
            keys::ENTER | keys::KEYPAD_ENTER => Some(Edit::Insert('\n')),
            N if shortcut => return self.act(Action::NewChat),
            _ => keyboard::edit(self.layout(), key),
        };
        if let Some(edit) = edit {
            self.editor.edit(&mut self.fonts, edit);
        }
    }

    pub fn write(&mut self, letter: char) {
        self.editor.insert(letter);
    }
}

pub(super) fn is_in_menu(action: Action) -> bool {
    matches!(
        action,
        Action::OpenKept(_)
            | Action::OpenRooms(_)
            | Action::OpenChat
            | Action::OpenDevices
            | Action::OpenAutomation
            | Action::OpenTasks
            | Action::OpenMusic
            | Action::OpenUpcycling
    )
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::super::{Effect, Question};
    use super::*;
    use evolos_actions::Call;
    use evolos_protocol::ToManager;
    use evolos_setup::Section;
    use std::{vec, vec::Vec};

    #[test]
    fn movements_are_joined_but_no_click_is_lost() {
        let at = |x, pressed| WindowEvent::Pointer { x, y: 0, pressed };
        let key = WindowEvent::Key(Key::default());
        let (up, down) = (false, true);
        let events = [
            at(1, up),
            at(2, up),
            at(3, down),
            at(4, down),
            at(5, down),
            key,
            at(6, down),
            at(7, up),
            at(8, up),
            at(9, up),
        ];
        let mut moves = Moves::default();
        let mut left: Vec<_> = events
            .iter()
            .filter_map(|&event| moves.add(event))
            .collect();
        left.extend(moves.take());
        let expected = [
            at(2, up),
            at(3, down),
            at(5, down),
            key,
            at(6, down),
            at(7, up),
            at(9, up),
        ];
        assert_eq!(left, expected);
        assert_eq!(moves.take(), None);
    }

    #[test]
    fn everything_works_without_a_mouse() {
        let mut app = started();
        let mut seen = vec![];
        loop {
            press(&mut app, keys::TAB);
            match app.focus {
                Some(action) if !seen.contains(&action) => seen.push(action),
                _ => break,
            }
        }
        assert_eq!(app.focus, None, "the way ends in the text field");
        for action in [
            Action::ToggleCells,
            Action::Open(Section::Model),
            Action::Open(Section::Network),
            Action::Open(Section::Keyboard),
            Action::NewChat,
            Action::Starter(2),
        ] {
            assert!(seen.contains(&action), "{action:?}");
        }
        write(&mut app, "show cells\n");
        assert_eq!(app.focus, Some(Action::SelectCell(1)));
        let mut seen = vec![];
        while !seen.contains(&app.focus) {
            seen.push(app.focus);
            press(&mut app, keys::TAB);
        }
        for action in [Action::ClosePanel, Action::EndCell(1), Action::Crash] {
            assert!(seen.contains(&Some(action)), "{action:?}");
        }
        while app.focus != Some(Action::ClosePanel) {
            press(&mut app, keys::TAB);
        }
        press(&mut app, keys::ENTER);
        assert_eq!((app.shown, app.focus), (None, None));
        app.setup.is_finished = true;
        while app.focus != Some(Action::Open(Section::Keyboard)) {
            press(&mut app, keys::TAB);
        }
        press(&mut app, keys::SPACE);
        assert_eq!(app.view, View::Setup);
        press(&mut app, keys::UP);
        while app.setup.section() != Section::Power {
            press(&mut app, keys::DOWN);
        }
        press(&mut app, keys::RIGHT);
        press(&mut app, keys::RIGHT);
        press(&mut app, keys::ENTER);
        assert_eq!(app.question, Some(Question::Call(Call::Restart)));
        press(&mut app, keys::RIGHT);
        press(&mut app, keys::ENTER);
        assert_eq!(app.take_effects(), [Effect::Manager(ToManager::Restart)]);
    }

    #[test]
    fn what_the_cells_cover_cannot_be_used() {
        let mut app = started();
        app.window(WindowEvent::Surface {
            width: 800,
            height: 600,
        });
        click(&mut app, Action::ToggleCells);
        assert!(is_shown(&mut app, Action::Open(Section::Keyboard)));
        assert!(!is_shown(&mut app, Action::Starter(0)) && !is_shown(&mut app, Action::Write));
        write(&mut app, "hello\n");
        assert!(app.editor.letters().is_empty());
        for _ in 0..20 {
            press(&mut app, keys::TAB);
            assert_ne!(app.focus, None);
        }
        press(&mut app, keys::ESCAPE);
        write(&mut app, "hello");
        assert_eq!(app.editor.text(), "hello");
    }

    #[test]
    fn scrolling_up_stops_following() {
        let mut app = started();
        write(&mut app, "hello\n");
        for _ in 0..100 {
            app.model(text(0, "line\n\n"));
        }
        app.view();
        assert!(app.scroll.top > 0 && !is_shown(&mut app, Action::Latest));
        app.window(WindowEvent::Wheel(2));
        app.view();
        let top = app.scroll.top;
        app.model(text(0, "more\n\nand more"));
        app.view();
        assert_eq!(app.scroll.top, top);
        click(&mut app, Action::Latest);
        assert_eq!(app.scroll.top, app.scroll.limit);
        for steps in [i32::MIN, i32::MAX] {
            app.window(WindowEvent::Wheel(steps));
            app.view();
        }
    }

    #[test]
    fn the_cursor_moves_between_lines() {
        let mut app = started();
        let words = "word ".repeat(60);
        words.chars().for_each(|letter| app.editor.insert(letter));
        app.view();
        let lines = app.editor.lines(&mut app.fonts);
        assert!(lines.len() > 2);
        press(&mut app, keys::HOME);
        assert_eq!(app.editor.cursor(), lines.last().unwrap().start);
        press(&mut app, keys::UP);
        let line = &lines[lines.len() - 2];
        assert_eq!(app.editor.cursor(), line.start);
        press(&mut app, keys::END);
        assert_eq!(app.editor.cursor(), line.end - 1);
        (0..9).for_each(|_| press(&mut app, keys::UP));
        assert_eq!(app.editor.cursor(), 0);
        click(&mut app, Action::Write);
        assert_ne!(app.editor.cursor(), 0);
    }
}
