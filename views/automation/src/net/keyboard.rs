//! What keys and letters do in the net: everything there works without a mouse.

use evolos_actions::Layout;
use evolos_elements::{
    editor::{Edit, Editor},
    flow::{Scroll, Stop},
    font::Fonts,
    paint::Rect,
};
use evolos_protocol::{Key as Pressed, keys};
use evolos_setup::keyboard;

use super::{
    devices::EditStep,
    draft::{Dial, DraftStep},
    state::Step,
};
use crate::{
    nets::About,
    state::{Action, Automation},
};

impl Automation {
    /// What letters go to now.
    pub(crate) fn is_writing(&self) -> bool {
        matches!(
            self.focus,
            Some(Action::Net(
                Step::Draft(
                    DraftStep::Search
                        | DraftStep::Words
                        | DraftStep::Dial(Dial::Long | Dial::Limit)
                ) | Step::Edit(EditStep::Name)
            ))
        )
    }

    pub(crate) fn key_in_net(
        &mut self,
        fonts: &mut Fonts,
        key: Pressed,
        layout: Layout,
    ) -> Option<Action> {
        // Something can be gone since the last picture.
        self.refresh_net();
        let (writes, dial) = (self.is_writing(), self.dial());
        match key.usage {
            keys::ESCAPE if self.can_go_back() => return Some(Action::Net(Step::Back)),
            keys::ESCAPE => return Some(Action::Close),
            keys::TAB => self.move_focus(!key.shift),
            keys::PAGE_UP | keys::PAGE_DOWN => self.net.page_by(key.usage == keys::PAGE_DOWN),
            keys::UP | keys::DOWN if dial.is_some() => {
                let up = key.usage == keys::UP;
                let dial = dial?;
                self.draft_step(DraftStep::Turn(dial, up));
                self.go(Some(Action::Net(Step::Draft(DraftStep::Dial(dial)))));
            }
            keys::ENTER | keys::KEYPAD_ENTER if writes || dial.is_some() => {
                self.enter_in_net();
            }
            keys::UP | keys::DOWN => {
                self.go_toward((0, if key.usage == keys::UP { -1 } else { 1 }))
            }
            keys::LEFT if !writes => self.go_toward((-1, 0)),
            keys::RIGHT if !writes => self.go_toward((1, 0)),
            keys::ENTER | keys::KEYPAD_ENTER => return self.enter(),
            keys::SPACE if !writes => return self.enter(),
            _ => {
                if let Some(edit) = keyboard::edit(layout, key) {
                    self.edit_in_net(fonts, edit);
                }
            }
        }
        None
    }

    /// The number of a draft that has the focus.
    fn dial(&self) -> Option<Dial> {
        match self.focus {
            Some(Action::Net(Step::Draft(DraftStep::Dial(dial)))) => Some(dial),
            _ => None,
        }
    }

    pub(crate) fn letter_in_net(&mut self, fonts: &mut Fonts, letter: char) {
        self.edit_in_net(fonts, Edit::Insert(letter));
    }

    fn edit_in_net(&mut self, fonts: &mut Fonts, edit: Edit) {
        let Some(Action::Net(focus)) = self.focus else {
            return;
        };
        if focus == Step::Edit(EditStep::Name) {
            return self.edit_name_of_net(fonts, edit);
        }
        let focus = self.search_instead(focus, edit);
        let is_saving = self.nets.is_saving(About::Draft);
        let Some(draft) = self.net.draft.as_mut().filter(|_| !is_saving) else {
            return;
        };
        match focus {
            Step::Draft(DraftStep::Search) => {
                draft.search.edit(fonts, edit);
                (draft.rows, draft.scroll) = (None, Scroll::default());
            }
            Step::Draft(DraftStep::Words) => {
                draft.edit_words(fonts, edit);
                self.net.changed();
            }
            Step::Draft(DraftStep::Dial(Dial::Long | Dial::Limit)) => {
                let is_number = |letter: char| letter.is_ascii_digit() || ".,-".contains(letter);
                if !matches!(edit, Edit::Insert(letter) if !is_number(letter)) {
                    draft.edit_number(fonts, edit);
                    self.net.changed();
                }
            }
            Step::Draft(DraftStep::Dial(dial)) => {
                let digit = match edit {
                    Edit::Insert(letter) => letter.to_digit(10),
                    _ => None,
                };
                if let Some(digit) = digit {
                    let next = draft.digit(dial, digit as u16);
                    self.net.changed();
                    if let Some(next) = next {
                        self.go(Some(Action::Net(Step::Draft(DraftStep::Dial(next)))));
                    }
                }
            }
            _ => {}
        }
    }

    /// Whether nothing in the net takes the letters that somebody writes now, so
    /// that they mean the line of the chat.
    pub fn leaves_letters(&self) -> bool {
        if self.is_empty() {
            // There is no list yet, so there is no search either.
            return !self.writes();
        }
        self.is_net_shown() && !self.is_writing() && self.dial().is_none() && !self.can_search()
    }

    /// Whoever writes while they look at a long list means its search.
    fn search_instead(&mut self, focus: Step, edit: Edit) -> Step {
        let writes = matches!(edit, Edit::Insert(letter) if letter != ' ');
        if !(writes && self.can_search()) {
            return focus;
        }
        let search = Step::Draft(DraftStep::Search);
        self.go(Some(Action::Net(search)));
        search
    }

    /// The focus is in a list that has a search.
    fn can_search(&self) -> bool {
        use DraftStep::{Contact, Group, Output, Search, Value, You};
        let is_row = matches!(
            self.focus,
            Some(Action::Net(Step::Draft(
                Contact(_) | Value(_) | Output(_) | Group(_) | You
            )))
        );
        let search = Action::Net(Step::Draft(Search));
        is_row && self.stops.iter().any(|stop| stop.action == search)
    }

    /// Enter in a field goes on to what the person wants to do next.
    fn enter_in_net(&mut self) {
        match self.focus {
            Some(Action::Net(Step::Draft(DraftStep::Search))) => {
                // The first that fits.
                let is_row = |stop: &&Stop<Action>| {
                    use DraftStep::{Contact, Group, Output, Value, You};
                    let row = Step::Draft(match stop.action {
                        Action::Net(Step::Draft(did)) => did,
                        _ => return false,
                    });
                    matches!(
                        row,
                        Step::Draft(Contact(_) | Value(_) | Output(_) | Group(_) | You)
                    )
                };
                let first = self.stops.iter().find(is_row).copied();
                self.go_to_stop(first);
            }
            Some(Action::Net(Step::Edit(_))) => self.move_focus(true),
            _ => self.draft_step(DraftStep::Done),
        }
    }

    /// The field below the pointer, with the cursor where the person clicked. Returns
    /// whether the action was one.
    pub(crate) fn point_in_field(
        &mut self,
        fonts: &mut Fonts,
        action: Action,
        place: (i32, i32),
    ) -> bool {
        let Action::Net(step) = action else {
            return false;
        };
        let (draft, edit) = (self.net.draft.as_mut(), self.net.edit.as_mut());
        let editor: Option<&mut Editor> = match step {
            Step::Draft(DraftStep::Search) => draft.map(|draft| &mut draft.search),
            Step::Draft(DraftStep::Words) => draft.map(|draft| &mut draft.words),
            Step::Draft(DraftStep::Dial(Dial::Long | Dial::Limit)) => {
                draft.map(|draft| &mut draft.number)
            }
            Step::Edit(EditStep::Name) => edit.map(|edit| &mut edit.name),
            _ => None,
        };
        let Some(editor) = editor else {
            return false;
        };
        editor.point(fonts, place);
        self.go(Some(action));
        true
    }

    /// Goes to the closest one in a direction, rather straight than sideways.
    fn go_toward(&mut self, (right, down): (i32, i32)) {
        let now = self.focus;
        let from = self.stops.iter().find(|stop| Some(stop.action) == now);
        let from = from.map_or(Rect::default(), |stop| stop.area);
        if now.is_none() || from.is_empty() {
            // Into the net and not to the buttons above it.
            let is_node = |stop: &&Stop<Action>| {
                let is_draft = matches!(stop.action, Action::Net(Step::Draft(_)));
                is_draft || matches!(stop.action, Action::Net(Step::Node(_)))
            };
            let mut stops = self.stops.iter();
            let first = stops.find(is_node).or_else(|| self.stops.first());
            return self.go_to_stop(first.copied());
        }
        let middle = |area: Rect| (area.x + area.width / 2, area.y + area.height / 2);
        let start = middle(from);
        let distance = |stop: &Stop<Action>| {
            let (x, y) = middle(stop.area);
            let (across, below) = (x - start.0, y - start.1);
            let along = across * right + below * down;
            let aside = (across * down).abs() + (below * right).abs();
            (along > 0 && Some(stop.action) != now).then_some(along + 3 * aside)
        };
        let stops = self.stops.iter();
        let found = stops.filter_map(|stop| Some((distance(stop)?, *stop)));
        let found = found.min_by_key(|(distance, _)| *distance);
        self.go_to_stop(found.map(|(_, stop)| stop));
    }

    fn go_to_stop(&mut self, stop: Option<Stop<Action>>) {
        if let Some(stop) = stop {
            self.go(Some(stop.action));
            self.net.show(&stop);
        }
    }
}
