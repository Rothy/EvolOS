//! Draws the choice of what belongs to a group, in place of the list.

use alloc::{string::String, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    editor::Editor,
    field::Field,
    flow::{At, Flow, Row as Beside},
    font::Face,
    paint::Rect,
    scene::{Button, Look},
    select::Choice as Segment,
    style::{
        BESIDE, BODY, BUTTON, GAP, HEADING, INSET, LINE, MARGIN, MARK, MUTED, NEAR, RADIUS, SMALL,
        TEXT, TITLE,
    },
};
use evolos_protocol::Member;

use super::{
    About, GroupStep, Pick,
    choice::{Choice, Row},
    watches, words,
};
use crate::{
    cards::value,
    state::{Action, Automation},
    view::{LIST, STRIP, Scene, is_seen},
    words::{kind_name, plain},
};

/// Less room for the things below the buttons is no help, so everything scrolls then.
const LEAST_LIST: i32 = 200;

fn step(step: GroupStep) -> Option<Action> {
    Some(Action::Group(step))
}

impl Automation {
    pub(crate) fn draw_choice(&mut self, scene: &mut Scene, whole: Rect) {
        self.refresh_choice();
        let why_not = self.why_not_saved();
        let Some(mut choice) = self.groups.choice.take() else {
            return;
        };
        let mut search = take(&mut self.search);
        let mut scroll = take(&mut self.list);
        let width = LIST.min(whole.width - 2 * MARGIN).max(1);
        let at = At::new((whole.width - width) / 2, MARGIN, width);
        let edge = whole.width - STRIP;
        let mut head = |scene: &mut Scene, at: At, choice: &mut Choice| {
            self.draw_head_of_choice(scene, at, choice, &mut search, why_not.as_deref(), edge)
        };
        let height = scene.measure(|scene| head(scene, at, &mut choice));
        let top = MARGIN + height + NEAR;
        let is_fixed = whole.height - top >= LEAST_LIST;
        let area = if is_fixed {
            head(scene, at, &mut choice);
            Rect::new(0, top, whole.width, whole.height - top)
        } else {
            whole
        };
        scene.scroll(area, width, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            if !is_fixed {
                flow.add(|at| head(scene, at, &mut choice));
            }
            if !choice.is_asked_to_remove {
                flow.add(|at| self.draw_when(scene, at, &choice));
                flow.add(|at| self.draw_rows(scene, at, &choice));
            }
            flow.height()
        });
        (self.search, self.list) = (search, scroll);
        self.groups.choice = Some(choice);
    }

    /// The title, the buttons, the search and the name.
    fn draw_head_of_choice(
        &self,
        scene: &mut Scene,
        at: At,
        choice: &mut Choice,
        search: &mut Editor,
        why_not: Option<&str>,
        // Of what is free beside the button that closes the view.
        edge: i32,
    ) -> i32 {
        let is_saving = self.groups.is_saving(About::Choice);
        let mut flow = Flow::new(at);
        if choice.is_asked_to_remove {
            let name = choice.before.as_ref();
            let title = words::remove(name.map_or("", |(_, group)| &group.name));
            let keep = step(GroupStep::AskToRemove(false)).filter(|_| !is_saving);
            let remove = step(GroupStep::Remove);
            let remove = remove.filter(|_| !is_saving && self.may_change_groups());
            let buttons = [
                Button::new(keep, words::KEEP, Look::Outlined),
                Button::new(remove, words::REMOVE, Look::Danger),
            ];
            let width = at.width - STRIP;
            flow.add(|at| scene.heading(At::new(at.x, at.y, width), 1, words::CHANGE_TITLE));
            if self.groups.is_not_saved(About::Choice) {
                flow.add(|at| scene.alert(at, Tone::Warning, "", words::NOT_REMOVED));
            }
            let is_watched = name.is_some_and(|(_, group)| watches(group));
            let text = if is_watched {
                words::REMOVED_WATCHED
            } else {
                words::REMOVED
            };
            flow.add(|at| scene.alert(at, Tone::Warning, &title, text));
            flow.near(|at| scene.buttons(at, &buttons));
            if is_saving {
                flow.near(|at| scene.note(at, words::SAVING));
            }
            return flow.height();
        }
        let is_new = choice.before.is_none();
        let title = if is_new {
            words::NEW
        } else {
            words::CHANGE_TITLE
        };
        flow.add(|at| scene.heading(at, 1, title));
        let may = |action: Option<Action>| action.filter(|_| !is_saving);
        let save = may(step(GroupStep::Save)).filter(|_| why_not.is_none());
        let mut buttons = Vec::from([
            Button::new(save, words::SAVE, Look::Strong),
            Button::new(may(step(GroupStep::Cancel)), words::CANCEL, Look::Outlined),
        ]);
        if !is_new {
            let ask = may(step(GroupStep::AskToRemove(true)));
            buttons.push(Button::new(ask, words::REMOVE, Look::Outlined));
        }
        let widths = buttons.iter().map(|one| scene.width_of(one) + BESIDE);
        let own = widths.sum::<i32>() - BESIDE;
        let title = scene.fonts.width(TITLE.style(Face::Bold), title) as i32 + GAP;
        // Beside the title, but not below the button that closes the view.
        let right = (at.x + at.width).min(edge);
        let is_beside = at.x + title + own <= right;
        let mut draw_fields = |scene: &mut Scene, at: At, choice: &mut Choice| {
            let mut fields = Beside::new(at, &[1, 1]);
            fields.add(|at| {
                let field = Field {
                    label: words::SEARCH,
                    placeholder: words::SEARCH_HINT,
                    ..Field::default()
                };
                scene.field(at, &field, search, Some(Action::Search))
            });
            fields.add(|at| {
                let field = Field {
                    label: words::NAME,
                    placeholder: &choice.suggested,
                    ..Field::default()
                };
                let action = may(step(GroupStep::Name));
                scene.field(at, &field, &mut choice.name, action)
            });
            fields.height()
        };
        flow.add(|at| draw_fields(scene, at, choice));
        if is_beside {
            let place = At::new(right - own, at.y + (TITLE.1 - BUTTON) / 2, own);
            scene.buttons(place, &buttons);
        } else {
            flow.add(|at| scene.buttons(at, &buttons));
        }
        if choice.is_new_elsewhere {
            flow.add(|at| scene.alert(at, Tone::Info, "", words::CHANGED_ELSEWHERE));
        }
        if choice.is_gone {
            flow.add(|at| scene.alert(at, Tone::Warning, "", words::NOT_THERE));
        }
        if self.groups.is_not_saved(About::Choice) {
            flow.add(|at| scene.alert(at, Tone::Warning, "", words::NOT_SAVED));
        }
        let count = choice.selected.len();
        let state = match why_not {
            _ if is_saving => String::from(words::SAVING),
            Some(why) => why.into(),
            None => words::selected(count, &choice.names),
        };
        flow.near(|at| scene.note(at, &state));
        flow.height()
    }

    /// The answer of a group that has one, or can get one.
    fn draw_when(&self, scene: &mut Scene, at: At, choice: &Choice) -> i32 {
        if choice.before.is_none() || !choice.has_contacts {
            return 0;
        }
        let is_saving = self.groups.is_saving(About::Choice);
        let choices = words::ANSWERS.map(|(tells, label)| {
            let action = step(GroupStep::When(tells)).filter(|_| !is_saving);
            Segment::new(label, action)
        });
        let mut all = words::ANSWERS.iter();
        let selected = all.position(|(tells, _)| choice.tells == Some(*tells));
        scene.segments(at, words::QUESTION, &choices, selected)
    }

    fn draw_rows(&self, scene: &mut Scene, at: At, choice: &Choice) -> i32 {
        let Some(rows) = choice.rows.as_ref().filter(|rows| !rows.is_empty()) else {
            return scene.empty(at, "Nothing fits", "Change the search.", &[]);
        };
        let is_saving = self.groups.is_saving(About::Choice);
        let mut y = at.y;
        for row in rows {
            let room = match row {
                Row::Missing => Some(words::MISSING_TITLE),
                Row::Room(of) => {
                    let room = of.and_then(|pick| self.room_of(pick));
                    Some(room.unwrap_or(words::NO_ROOM))
                }
                _ => None,
            };
            if let Some(name) = room {
                y += if y > at.y { GAP } else { 0 };
                let area = Rect::new(at.x, y, at.width, HEADING.1 + NEAR);
                if is_seen(scene, area) {
                    let name = scene.shortened(HEADING, Face::Bold, name, at.width);
                    scene.text((at.x, y), HEADING, Face::Bold, TEXT, &name);
                    let line = Rect::new(at.x, area.bottom() - 1, at.width, 1);
                    scene.fill(line, 0, LINE);
                }
                y += HEADING.1 + NEAR;
                continue;
            }
            let (pick, inset) = match row {
                Row::Device(owner, _) => (Pick::Device(*owner), INSET),
                // Below its device, so everybody sees what belongs to it.
                Row::One(Pick::Missing(place)) => (Pick::Missing(*place), INSET),
                Row::One(pick) => (*pick, INSET + MARK + BESIDE),
                Row::Missing | Row::Room(_) => continue,
            };
            let action = step(GroupStep::Pick(pick)).filter(|_| !is_saving);
            let area = Rect::new(at.x + inset, y, at.width - inset, BUTTON);
            y += BUTTON;
            if is_seen(scene, area) {
                self.draw_pick(scene, area, choice, row, action);
            } else if let Some(action) = action {
                // The keyboard also reaches what is scrolled away.
                scene.active(area, RADIUS, action);
            }
        }
        y - at.y
    }

    fn draw_pick(
        &self,
        scene: &mut Scene,
        area: Rect,
        choice: &Choice,
        row: &Row,
        action: Option<Action>,
    ) {
        let (name, about, is_picked) = match row {
            Row::Device(owner, of) => {
                let name = words::all_of(self.device_of(*of).unwrap_or_default());
                let is_picked = choice.picked.contains(&Member::Device(*owner));
                (name, String::from(words::WITH_LATER), is_picked)
            }
            Row::One(Pick::Thing(number)) => {
                let (Some(one), Some(id)) = (self.things.get(*number), self.things.id_of(*number))
                else {
                    return;
                };
                let about = match one.about() {
                    "" => kind_name(one.kind),
                    about => about,
                };
                (one.name().into(), about.into(), choice.is_picked(id))
            }
            Row::One(Pick::Value(number)) => {
                let Some(one) = self.sensors.get(*number) else {
                    return;
                };
                (one.what.clone(), value(one), choice.is_picked(&one.id))
            }
            Row::One(Pick::Missing(place)) => {
                let Some(member) = choice.member_before(*place) else {
                    return;
                };
                let name = match member {
                    Member::Thing(id) => plain(&id.name).collect(),
                    Member::Device(_) => words::MISSING_DEVICE.into(),
                };
                (name, String::new(), choice.picked.contains(member))
            }
            _ => return,
        };
        // The whole line can be used, not only the words.
        if let Some(action) = action {
            scene.hit(area, action);
        }
        let left = MARK + BESIDE;
        let name = scene.shortened(BODY, Face::Regular, &name, (area.width - left) * 3 / 5);
        let at = At::new(area.x, area.y, area.width);
        scene.checkbox(at, &name, is_picked, action);
        let name = scene.fonts.width(BODY.style(Face::Regular), &name) as i32 + 1;
        let x = area.x + left + name + GAP;
        let about = scene.shortened(SMALL, Face::Regular, &about, area.right() - x);
        let y = area.y + (BUTTON - BODY.1) / 2 + BODY.baseline() - SMALL.baseline();
        scene.text((x, y), SMALL, Face::Regular, MUTED, &about);
    }

    fn room_of(&self, pick: Pick) -> Option<&str> {
        match pick {
            Pick::Thing(number) => self.things.get(number)?.room(),
            Pick::Value(number) => self.sensors.get(number)?.room.as_deref(),
            Pick::Device(_) | Pick::Missing(_) => None,
        }
    }

    fn device_of(&self, pick: Pick) -> Option<&str> {
        match pick {
            Pick::Thing(number) => Some(self.things.get(number)?.from()),
            Pick::Value(number) => Some(&self.sensors.get(number)?.from),
            Pick::Device(_) | Pick::Missing(_) => None,
        }
    }
}
