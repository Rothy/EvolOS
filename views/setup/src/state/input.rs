//! What mouse and keyboard mean. The program around it carries out what
//! these return.

use super::{Setup, zone_action};
use crate::{Action, Field, Section, keyboard};
use evolos_actions::{Call, Layout, RemoteComputer};
use evolos_elements::{
    editor::{Edit, Editor},
    flow::{Stop, is_at_end, next_stop},
    font::Fonts,
};
use evolos_protocol::{Key, keys};

impl Setup {
    fn editor(&mut self, field: Field) -> &mut Editor {
        match field {
            Field::Try => &mut self.trial,
            Field::Zone => &mut self.zone_search,
            Field::Computer => &mut self.remote,
            Field::Passphrase => &mut self.passphrase,
            Field::WifiPassword => &mut self.wifi.password,
            Field::NewPassphrase => &mut self.wifi.new_passphrase,
        }
    }

    /// What Enter does in a field.
    fn submitted(&mut self, field: Field) -> Option<Action> {
        match field {
            Field::Try => None,
            Field::Passphrase => self.can_unlock().then_some(Action::Unlock),
            Field::WifiPassword => self.can_join_wifi().then_some(Action::JoinWifi),
            Field::NewPassphrase => self.can_make_keys().then_some(Action::MakeKeys),
            Field::Zone if self.zone_search.is_blank() => None,
            Field::Zone => self.found_zones().first().map(|zone| zone_action(zone)),
            Field::Computer => {
                let computer = self.remote.text().parse::<RemoteComputer>().ok();
                self.is_computer_wrong = computer.is_none();
                let computer = computer.filter(|_| self.can_find())?;
                Some(Action::Run(Call::FindModels(Some(computer))))
            }
        }
    }

    pub fn wheel(&mut self, steps: i32) {
        self.awaits_models = false;
        let scroll = if self.question.is_some() {
            &mut self.dialog
        } else if self.overview.area.contains(self.pointer) {
            &mut self.overview
        } else {
            &mut self.scroll
        };
        scroll.wheel(steps);
    }

    pub fn point(&mut self, fonts: &mut Fonts, place: (i32, i32), button: bool) -> Option<Action> {
        self.pointer = place;
        let mut hits = self.hits.iter().rev();
        let hit = hits.find(|(area, _)| area.contains(place));
        let hit = hit.map(|&(_, action)| action);
        self.hover = hit;
        let was_pressed = core::mem::replace(&mut self.button, button);
        if button && !was_pressed {
            self.awaits_models = false;
            self.pressed = hit;
        }
        if button || !was_pressed {
            return None;
        }
        let action = self.pressed.take().filter(|&action| hit == Some(action))?;
        self.focus = None;
        match action {
            Action::Write(field) => {
                self.focus = Some(action);
                self.editor(field).point(fonts, place);
                None
            }
            Action::FindOnComputer => self.submitted(Field::Computer),
            _ => Some(action),
        }
    }

    /// `layout` is the one of the keyboard that the key is on.
    pub fn key(&mut self, fonts: &mut Fonts, key: Key, layout: Layout) -> Option<Action> {
        self.awaits_models = false;
        let field = match self.focus {
            Some(Action::Write(field)) => Some(field),
            _ => None,
        };
        match key.usage {
            keys::ESCAPE if self.question.is_some() => return Some(Action::Cancel),
            keys::ESCAPE => return Some(Action::Close),
            keys::TAB => self.move_focus(!key.shift),
            keys::PAGE_UP | keys::PAGE_DOWN => {
                let scroll = if self.question.is_some() {
                    &mut self.dialog
                } else {
                    &mut self.scroll
                };
                scroll.page(key.usage == keys::PAGE_DOWN);
            }
            keys::UP | keys::DOWN => match self.focus {
                Some(Action::Open(section)) if self.question.is_none() => {
                    return self.beside(section, key.usage == keys::DOWN);
                }
                _ => self.move_focus(key.usage == keys::DOWN),
            },
            keys::ENTER | keys::KEYPAD_ENTER if field.is_some() => {
                return field.and_then(|field| self.submitted(field));
            }
            keys::LEFT | keys::RIGHT if field.is_none() => {
                let forward = key.usage == keys::RIGHT;
                match self.focus {
                    Some(action @ Action::Open(_)) => {
                        self.enters = forward;
                        return forward.then_some(action);
                    }
                    _ => self.move_focus(forward),
                }
            }
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE if field.is_none() => {
                return match self.focus? {
                    Action::FindOnComputer => self.submitted(Field::Computer),
                    action => {
                        self.enters = matches!(action, Action::Open(_));
                        Some(action)
                    }
                };
            }
            _ if self.question.is_none() => self.write(fonts, key, layout),
            _ => {}
        }
        None
    }

    /// The section above or below, with the focus on it.
    fn beside(&mut self, section: Section, down: bool) -> Option<Action> {
        let place = Section::ALL.iter().position(|&one| one == section)?;
        let next = if down {
            place + 1
        } else {
            place.checked_sub(1)?
        };
        let action = Action::Open(*Section::ALL.get(next)?);
        self.focus = Some(action);
        Some(action)
    }

    fn write(&mut self, fonts: &mut Fonts, key: Key, layout: Layout) {
        let Some(edit) = keyboard::edit(layout, key) else {
            return;
        };
        let field = match (self.focus, self.section) {
            (Some(Action::Write(field)), _) => field,
            // Whoever just begins to write means the field of the section.
            (_, Section::Keyboard) if matches!(edit, Edit::Insert(_)) => Field::Try,
            (_, Section::Zone) if matches!(edit, Edit::Insert(_)) => Field::Zone,
            _ => return,
        };
        self.focus = Some(Action::Write(field));
        self.editor(field).edit(fonts, edit);
        match field {
            Field::Zone => self.shows_all_zones = false,
            Field::Computer => self.is_computer_wrong = false,
            Field::Passphrase => self.keys.is_wrong = false,
            Field::WifiPassword => self.wifi.is_wrong = false,
            Field::Try | Field::NewPassphrase => {}
        }
    }

    /// Whether the Tab key would leave the view. A dialog keeps it.
    pub fn is_at_end(&self, forward: bool) -> bool {
        self.question.is_none() && is_at_end(&self.stops, self.focus, forward)
    }

    /// Something around the view has the focus now.
    pub fn leave_focus(&mut self) {
        if self.question.is_none() {
            self.focus = None;
        }
    }

    pub fn move_focus(&mut self, forward: bool) {
        if let Some(stop) = next_stop(&self.stops, self.focus, forward) {
            self.focus = Some(stop.action);
            self.show(&stop);
        }
    }

    pub(crate) fn show(&mut self, stop: &Stop<Action>) {
        for scroll in [&mut self.scroll, &mut self.overview, &mut self.dialog] {
            scroll.show(stop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use crate::Effect;
    use alloc::vec;
    use evolos_protocol::{Saving, SettingsEvent, SettingsRequest};
    use evolos_zones::ZONES;

    /// On a slow PC, the list of models arrives when Setup is already open.
    #[test]
    fn a_new_list_of_models_takes_only_their_focus() {
        let mut screen = Screen::full();
        screen.open(Section::Model);
        for number in [Action::Show(0), Action::Load(0), Action::UseModel(0)] {
            screen.setup.focus = Some(number);
            screen.setup.library_lost();
            assert_eq!(screen.setup.focus, None);
        }
        screen.setup.focus = Some(Action::Write(Field::Computer));
        screen.setup.library_lost();
        assert_eq!(screen.setup.focus, Some(Action::Write(Field::Computer)));

        let mut screen = Screen::full();
        screen.open(Section::Keyboard);
        screen.setup.library_lost();
        screen.setup.keys_lost();
        assert_eq!(screen.press(keys::ENTER), Some(Action::Finish));
        assert!(screen.setup.is_finished);
    }

    #[test]
    fn enter_is_enough_at_the_first_start() {
        for size in [(1024, 768), (1920, 1080), (800, 600)] {
            let mut screen = Screen::full();
            screen.size = size;
            screen.open(Section::Keyboard);
            let main = screen.setup.hits.iter().find(|hit| hit.1 == Action::Finish);
            assert!(main.unwrap().0.bottom() <= size.1, "without scrolling");
            assert_eq!(screen.press(keys::ENTER), Some(Action::Finish));
            assert!(screen.setup.is_finished);
            screen.open(Section::Keyboard);
            screen.setup.take_effects();
            assert_eq!(screen.click(Action::Finish), Some(Action::Finish));
            assert_eq!(screen.setup.take_effects(), [], "it is saved already");
            assert_eq!(screen.press(keys::ESCAPE), Some(Action::Close));
        }
    }

    #[test]
    fn everything_works_without_a_mouse() {
        for size in [(1024, 768), (800, 600)] {
            let mut screen = Screen::full();
            screen.size = size;
            screen.setup.is_finished = true;
            screen.open(Section::Keyboard);
            for section in Section::ALL {
                assert_eq!(screen.setup.section, section);
                assert_eq!(screen.setup.focus, Some(Action::Open(section)));
                let mut seen = vec![];
                loop {
                    screen.press(keys::TAB);
                    let focus = screen.setup.focus.unwrap();
                    if seen.contains(&focus) {
                        break;
                    }
                    seen.push(focus);
                }
                assert_eq!(
                    seen.len(),
                    screen.setup.stops.len(),
                    "one action, one element"
                );
                for stop in &screen.setup.stops {
                    assert!(
                        seen.contains(&stop.action),
                        "{section:?}, {stop:?}, {seen:?}"
                    );
                }
                screen.setup.focus = Some(Action::Open(section));
                screen.press(keys::DOWN);
            }
            screen.press(keys::UP);
            assert_eq!(screen.setup.section, Section::Updates);
        }
    }

    #[test]
    fn the_focus_is_always_visible() {
        let mut screen = Screen::full();
        screen.size = (800, 600);
        screen.setup.settings(SettingsEvent::Saving(Saving::Fails));
        for section in Section::ALL {
            screen.open(section);
            for _ in 0..60 {
                screen.press(keys::TAB);
                let focus = screen.setup.focus.unwrap();
                let hits = &screen.setup.hits;
                assert!(hits.iter().any(|hit| hit.1 == focus), "{focus:?}");
            }
        }
    }

    #[test]
    fn the_keyboard_can_be_tried() {
        let mut screen = Screen::new();
        let german = Action::Run(Call::SetKeyboard(Layout::German));
        assert_eq!(screen.click(german), Some(german));
        assert_eq!(screen.setup.layout, Layout::German);
        screen.write("y");
        assert_eq!(screen.setup.trial.text(), "z", "writing begins at once");
        assert_eq!(screen.press(keys::ENTER), None);
        assert_eq!(screen.press(keys::ESCAPE), Some(Action::Close));
        let set = SettingsRequest::Set {
            name: "keyboard".into(),
            value: "german".into(),
        };
        assert_eq!(screen.setup.take_effects(), [Effect::Settings(set)]);
    }

    /// Whoever operates this computer from another one writes on their own keys.
    #[test]
    fn letters_are_those_on_the_keys_of_whoever_writes() {
        let mut screen = Screen::new();
        let y = Key {
            usage: keys::A + 24,
            ..Key::default()
        };
        for layout in [Layout::Us, Layout::German] {
            screen.setup.key(&mut screen.fonts, y, layout);
        }
        assert_eq!(screen.setup.layout, Layout::Us);
        assert_eq!(screen.setup.trial.text(), "yz");
    }

    #[test]
    fn a_zone_is_found_by_writing() {
        let mut screen = Screen::full();
        screen.open(Section::Zone);
        screen.write("berl");
        let berlin = evolos_zones::find("Europe/Berlin").unwrap();
        assert!(screen.is_shown(zone_action(berlin)));
        assert_eq!(screen.press(keys::ENTER), Some(zone_action(berlin)));
        assert_eq!(screen.setup.clock.zone.name, "Europe/Berlin");
        assert!(screen.setup.zone_search.is_blank());
        let set = SettingsRequest::Set {
            name: "zone".into(),
            value: "Europe/Berlin".into(),
        };
        assert_eq!(screen.setup.take_effects(), [Effect::Settings(set)]);

        screen.write("qqq");
        assert_eq!(screen.press(keys::ENTER), None, "no zone has this name");
        screen.setup.zone_search.clear();
        screen.click(Action::AllZones);
        let last = zone_action(ZONES.last().unwrap());
        assert!(screen.is_shown(last));
        assert_eq!(screen.click(last), Some(last));
        assert_eq!(screen.setup.clock.zone.name, ZONES.last().unwrap().name);
        assert!(!screen.is_shown(last), "the list is closed again");
    }
}
