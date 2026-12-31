//! Draws the groups above the list: one line for each, with how it goes, one switch for
//! all its outputs, and the one question.

use alloc::{string::String, vec::Vec};
use evolos_elements::{
    content::Tone,
    flow::{At, Flow, Stop},
    font::Face,
    paint::Rect,
    scene::{Button, Look},
    select::Choice as Segment,
    style::{
        AMBER, BESIDE, BODY, BUTTON, EDGE, GAP, HEADING, INSET, LINE, LIVING, MUTED, NEAR, RADIUS,
        ROW, SMALL, STROKE, SWITCH, TEXT,
    },
};
use evolos_protocol::{DevicesState, KnownGroup, Tells, ThingKind, Watched};

use super::{About, GroupStep, How, Known, Part, how::value_name, switch::All, words};
use crate::{
    apart::Runs,
    cards::value,
    state::{Action, Automation},
    things::Kept,
    view::{LAMP, Scene, WIDE, WITH_KEEPER, WITH_OTHER, is_seen},
    words::{long_ago, origin, plain, state_name},
};

/// A group as it is drawn now.
pub(crate) struct Line<'a> {
    pub number: u32,
    known: &'a KnownGroup,
    how: How<'a>,
}

fn step(step: GroupStep) -> Option<Action> {
    Some(Action::Group(step))
}

impl Automation {
    /// The groups that fit the search, from the top.
    pub(crate) fn fitting_groups(&self) -> Vec<(u32, &KnownGroup)> {
        let search = super::steps::small_search(&self.search);
        let search: Vec<&str> = super::steps::search_words(&search).collect();
        self.groups.sorted(&search)
    }

    pub(crate) fn shown_groups(&self) -> Vec<Line<'_>> {
        let all = self.fitting_groups().into_iter();
        let lines = all.map(|(number, known)| Line {
            number,
            known,
            how: self.how(&known.group),
        });
        lines.collect()
    }

    /// Whether it asks when to tell something. Another EvolOS that runs Automation asks
    /// there.
    pub(crate) fn asks_when(&self, known: &KnownGroup) -> bool {
        let is_contact =
            |part: &Part| matches!(part, Part::Thing(_, one) if one.kind == ThingKind::Contact);
        let is_open = known.group.tells.is_none() && self.may_change_groups();
        is_open && self.parts_of(&known.group.members).iter().any(is_contact)
    }

    pub(crate) fn draw_groups(&self, scene: &mut Scene, at: At, lines: &[Line]) -> i32 {
        let mut flow = Flow::new(at);
        if self.has_choice_aside() && self.groups.is_not_saved(About::Choice) {
            flow.add(|at| scene.alert(at, Tone::Warning, "", words::ASIDE_NOT_SAVED));
        }
        if self.groups.was_removed {
            flow.add(|at| scene.alert(at, Tone::Info, "", words::REMOVED_ELSEWHERE));
        }
        if self.groups.has_ignored {
            flow.add(|at| scene.alert(at, Tone::Warning, "", words::IGNORED));
        }
        if lines.is_empty() {
            return flow.height();
        }
        flow.add(|at| {
            scene.text((at.x, at.y), HEADING, Face::Bold, TEXT, words::HEADING);
            let height = HEADING.1 + NEAR;
            scene.fill(Rect::new(at.x, at.y + height - 1, at.width, 1), 0, LINE);
            let mut y = at.y + height;
            for line in lines {
                y += self.draw_group(scene, At { y, ..at }, line);
            }
            y - at.y
        });
        flow.height()
    }

    fn draw_group(&self, scene: &mut Scene, at: At, line: &Line) -> i32 {
        let inner = At::new(at.x + INSET, at.y + BESIDE, at.width - 2 * INSET);
        let mut flow = Flow::new(inner);
        flow.near(|at| {
            if at.width + 2 * INSET < WIDE {
                let mut flow = Flow::new(at);
                flow.near(|at| self.draw_state_of_group(scene, at, line));
                flow.near(|at| self.draw_tools(scene, at, line, false));
                return flow.height();
            }
            // What can be used stands at the right, below each other for all groups.
            let tools = self.width_of_tools(scene);
            let left = At::new(at.x, at.y, at.width - tools - GAP);
            let right = At::new(at.x + at.width - tools, at.y, tools);
            let height = self.draw_state_of_group(scene, left, line);
            height.max(self.draw_tools(scene, right, line, true))
        });
        flow.near(|at| self.draw_news_of_group(scene, at, line));
        if self.asks_when(line.known) {
            flow.add(|at| self.draw_question_of_group(scene, at, line));
        }
        if self.groups.open == Some(line.number) {
            flow.add(|at| self.draw_things_of_group(scene, at, line));
        }
        let height = BESIDE + flow.height() + BESIDE;
        scene.fill(Rect::new(at.x, at.y + height - 1, at.width, 1), 0, LINE);
        height
    }

    /// The name and how it goes.
    fn draw_state_of_group(&self, scene: &mut Scene, at: At, line: &Line) -> i32 {
        let group = &line.known.group;
        let name = scene.shortened(BODY, Face::Bold, &group.name, at.width);
        scene.text((at.x, at.y), BODY, Face::Bold, TEXT, &name);
        let mut flow = Flow::new(at);
        flow.add(|_| BODY.1);
        let sentence: String = match self.devices {
            // The states are where the devices are.
            DevicesState::Passive if matches!(self.runs, Runs::Elsewhere { .. }) => {
                WITH_OTHER.into()
            }
            DevicesState::Passive => WITH_KEEPER.into(),
            DevicesState::Missing => words::NOT_TOLD.into(),
            DevicesState::Active => line.how.sentence(),
        };
        // It is as large as the name, because it is what people look for.
        flow.near(|at| scene.body(at, &sentence));
        if self.devices != DevicesState::Passive {
            flow.near(|at| self.draw_note_of_group(scene, at, line));
        }
        if sentence.is_empty() {
            // Nothing is known now. The switches below stay where they are.
            flow.near(|_| BODY.1);
        }
        flow.height()
    }

    /// One of: what happens now, what is not known, and what EvolOS does about it. Its
    /// place stays also without a text, or the switches below would move while somebody
    /// clicks.
    fn draw_note_of_group(&self, scene: &mut Scene, at: At, line: &Line) -> i32 {
        let draw = |scene: &mut Scene, color, text: &str| {
            scene.paragraph((at.x, at.y), SMALL, Face::Regular, color, text, at.width)
        };
        let is_active = self.devices == DevicesState::Active;
        let longest = match line.known.group.tells {
            Some(Tells::Never) => Some(words::NOT_WATCHED),
            tells => tells.and_then(words::promise),
        };
        let longest = longest.filter(|_| is_active && !line.how.contacts.is_empty());
        let mut height = SMALL.1;
        if let Some(text) = longest {
            height = height.max(scene.measure(|scene| draw(scene, MUTED, text)));
        }
        let now = self.progress(line.number).or_else(|| {
            let is_saving = self.is_saving_group(line.number);
            is_saving.then(|| words::SAVING.into())
        });
        let doubt = if is_active && now.is_none() {
            let whole = line.how.doubt(true);
            // "Show each" has the names too.
            match scene.measure(|scene| draw(scene, AMBER, &whole)) <= height {
                true => whole,
                false => line.how.doubt(false),
            }
        } else {
            String::new()
        };
        let own = match (now, self.promise(line)) {
            (Some(now), _) => draw(scene, MUTED, &now),
            _ if !doubt.is_empty() => draw(scene, AMBER, &doubt),
            (_, Some(promise)) => draw(scene, MUTED, promise),
            _ => 0,
        };
        height.max(own)
    }

    /// What EvolOS does about it. Only while it is true.
    fn promise(&self, line: &Line) -> Option<&'static str> {
        let has_contacts = !line.how.contacts.is_empty();
        let is_kept = matches!(
            line.known.watched,
            Watched::Well | Watched::Beyond { .. } | Watched::Alert { .. }
        );
        match line.known.group.tells? {
            _ if !has_contacts || self.devices != DevicesState::Active => None,
            Tells::Never => Some(words::NOT_WATCHED),
            tells => words::promise(tells).filter(|_| is_kept),
        }
    }

    /// The same for all groups, so that their switches stand below each other.
    fn width_of_tools(&self, scene: &mut Scene) -> i32 {
        let labels = [words::SHOW_EACH, words::CHANGE];
        let buttons = labels.map(|label| scene.button_width(label));
        width_of_switch(scene) + GAP + buttons[0] + BESIDE + buttons[1]
    }

    /// The switch for all, and the buttons.
    fn draw_tools(&self, scene: &mut Scene, at: At, line: &Line, is_wide: bool) -> i32 {
        let number = line.number;
        let is_open = self.groups.open == Some(number);
        let show = if is_open {
            words::HIDE
        } else {
            words::SHOW_EACH
        };
        let show = Button::new(step(GroupStep::Show(number)), show, Look::Outlined);
        let mut buttons = Vec::from([show]);
        if self.devices != DevicesState::Passive {
            let may = self.may_change_groups() && !self.is_saving_group(number);
            let change = step(GroupStep::Change(number));
            let change = change.filter(|one| may || self.focus == Some(*one));
            buttons.push(Button::new(change, words::CHANGE, Look::Outlined));
        }
        let own = buttons.iter().map(|one| scene.width_of(one) + BESIDE);
        let own = own.sum::<i32>() - BESIDE;
        let width = width_of_switch(scene);
        self.draw_switch_of_group(scene, At::new(at.x, at.y, width), line);
        // Its place stays while no device is reached.
        let has_switch = !line.how.outputs.is_empty() && self.devices != DevicesState::Passive;
        if is_wide {
            scene.buttons(At::new(at.x + at.width - own, at.y, own), &buttons);
            return BUTTON;
        }
        if !has_switch {
            return scene.buttons(at, &buttons);
        }
        if width + GAP + own <= at.width {
            return scene.buttons(At::new(at.x + width + GAP, at.y, own), &buttons);
        }
        let height = BUTTON + BESIDE;
        height + scene.buttons(At::new(at.x, at.y + height, at.width), &buttons)
    }

    fn draw_switch_of_group(&self, scene: &mut Scene, at: At, line: &Line) {
        let action = |on| Some(Action::SwitchGroup(line.number, on));
        match self.state_of_all(&line.how.outputs) {
            All::Nothing => self.keep_focus_of_group(scene, at, line.number),
            All::Same(on) => _ = scene.switch(at, state_name(on), on, action(!on)),
            // A switch would claim that all are on, or that all are off.
            All::Mixed => {
                let labels = [(false, words::ALL_OFF), (true, words::ALL_ON)];
                let choices = labels.map(|(on, label)| Segment::new(label, action(on)));
                scene.segments(at, "", &choices, None);
            }
        }
    }

    /// As for the switch of one thing: the place stays, or the next key would begin at the
    /// top.
    fn keep_focus_of_group(&self, scene: &mut Scene, at: At, number: u32) {
        let is_here =
            |focus: &Action| matches!(focus, Action::SwitchGroup(one, _) if *one == number);
        if let Some(action) = self.focus.filter(is_here) {
            let area = Rect::new(at.x, at.y, at.width, BUTTON);
            scene.outline(area, RADIUS, TEXT, STROKE);
            scene.stops.push(Stop {
                action,
                area,
                clip: scene.clip,
            });
        }
    }

    /// What a person should know or do now.
    fn draw_news_of_group(&self, scene: &mut Scene, at: At, line: &Line) -> i32 {
        let mut flow = Flow::new(at);
        if self.groups.is_not_saved(About::Group(line.number)) {
            flow.add(|at| scene.alert(at, Tone::Warning, "", words::ANSWER_NOT_SAVED));
        }
        if let Some(text) = self.failure(line.number, &line.how) {
            flow.add(|at| scene.alert(at, Tone::Warning, "", &text));
        }
        let ago = |since| long_ago(since, self.now);
        let news = match line.known.watched {
            _ if self.devices != DevicesState::Active => None,
            Watched::Alert { since } => {
                let ago = ago(since);
                let text = words::open_for(line.how.since(since, ago.as_deref()));
                Some((Tone::Danger, text))
            }
            Watched::Silent { since } => {
                Some((Tone::Warning, words::silent(ago(since).as_deref())))
            }
            Watched::Gone => Some((Tone::Warning, words::GONE.into())),
            Watched::Away { .. } => Some((Tone::Warning, words::AWAY.into())),
            _ => None,
        };
        if let Some((tone, text)) = news {
            flow.add(|at| scene.alert(at, tone, "", &text));
        }
        flow.height()
    }

    fn draw_question_of_group(&self, scene: &mut Scene, at: At, line: &Line) -> i32 {
        let may = !self.is_saving_group(line.number);
        let answers = words::ANSWERS.map(|(tells, label)| {
            // The keyboard keeps its place while the answer is saved.
            let action = step(GroupStep::Tell(line.number, tells));
            let action = action.filter(|one| may || self.focus == Some(*one));
            Button::new(action, label, Look::Outlined)
        });
        let mut flow = Flow::new(at);
        flow.add(|at| scene.heading(at, 3, words::QUESTION));
        flow.near(|at| scene.buttons(at, &answers));
        if !line.how.watches {
            flow.near(|at| scene.note(at, words::QUESTION_NOTE));
        }
        flow.height()
    }

    /// Each thing with its state. A contact can be turned round here, because here a
    /// person sees whether it is wrong.
    fn draw_things_of_group(&self, scene: &mut Scene, at: At, line: &Line) -> i32 {
        let mut flow = Flow::new(at);
        if line.how.watches && !line.how.contacts.is_empty() {
            flow.add(|at| scene.note(at, words::TURN_NOTE));
        }
        flow.near(|at| {
            let mut y = at.y;
            let mut parts = self.parts_of(&line.known.group.members);
            parts.sort_by(compare);
            for part in parts {
                y += self.draw_part(scene, At { y, ..at }, line, part);
            }
            y - at.y
        });
        flow.height()
    }

    fn draw_part(&self, scene: &mut Scene, at: At, line: &Line, part: Part) -> i32 {
        let turn = match part {
            Part::Thing(number, one) if one.kind == ThingKind::Contact && line.how.watches => {
                let action = step(GroupStep::Turn(line.number, number));
                let may = self.may_change_groups() && !self.is_saving_group(line.number);
                let action = action.filter(|one| may || self.focus == Some(*one));
                Some(Button::new(action, words::TURN, Look::Outlined))
            }
            _ => None,
        };
        let button = turn.as_ref().map_or(0, |turn| scene.width_of(turn));
        let is_wide = at.width >= 2 * button + 2 * GAP;
        let below = i32::from(!is_wide && turn.is_some()) * (BUTTON + BESIDE);
        let height = ROW + SMALL.1 + below;
        let area = Rect::new(at.x, at.y, at.width, height);
        if let Some(turn) = &turn {
            let place = if is_wide {
                let y = at.y + (height - BUTTON) / 2;
                Rect::new(at.x + at.width - button, y, button, BUTTON)
            } else {
                let y = at.y + height - BUTTON - BESIDE;
                Rect::new(at.x, y, button.min(at.width), BUTTON)
            };
            match turn.action {
                // The keyboard also reaches what is scrolled away.
                Some(action) if !is_seen(scene, area) => _ = scene.active(place, RADIUS, action),
                _ => scene.shortened_button(place, turn),
            }
        }
        if !is_seen(scene, area) {
            return height;
        }
        let right = if is_wide && button > 0 {
            button + GAP
        } else {
            0
        };
        let width = at.width - right;
        let state = (at.x + width * 3 / 5, width * 2 / 5);
        let y = at.y + (ROW - BODY.1) / 2;
        let (name, about) = match part {
            Part::Thing(_, one) => (one.name().into(), place_of(one)),
            Part::Value(_, one) => (value_name(one), one.room.clone().unwrap_or_default()),
            Part::Missing(evolos_protocol::Member::Thing(id)) => {
                (plain(&id.name).collect(), String::new())
            }
            Part::Missing(_) => (String::from(words::MISSING_DEVICE), String::new()),
        };
        let left = width * 3 / 5 - BESIDE;
        let name = scene.shortened(BODY, Face::Regular, &name, left);
        scene.text((at.x, y), BODY, Face::Regular, TEXT, &name);
        let about = scene.shortened(SMALL, Face::Regular, &about, width);
        scene.text((at.x, y + BODY.1), SMALL, Face::Regular, MUTED, &about);
        let is_active = self.devices == DevicesState::Active;
        let (text, lamp): (String, Option<bool>) = match part {
            Part::Missing(_) => (words::MISSING.into(), None),
            _ if !is_active => (words::NOT_KNOWN.into(), None),
            Part::Value(_, one) => (value(one), None),
            Part::Thing(number, one) => {
                let mut contacts = line.how.contacts.iter();
                let contact = contacts.find(|(_, other, _)| *other == number);
                let known = contact.map_or_else(|| self.known(one), |(known, ..)| *known);
                match known {
                    Known::NotReached => (words::NOT_REACHED.into(), None),
                    Known::NotMeasured => (words::NOT_KNOWN.into(), None),
                    Known::Yes(open) if contact.is_some() && line.how.watches => {
                        let text = if open { words::OPEN } else { words::CLOSED };
                        // An open window stands out, not a closed one.
                        (text.into(), Some(open))
                    }
                    Known::Yes(on) => (state_name(on).into(), Some(on)),
                }
            }
        };
        let (mut x, mut room) = state;
        if let Some(is_on) = lamp {
            let lamp = Rect::new(x, at.y + (ROW - LAMP) / 2, LAMP, LAMP);
            if is_on {
                scene.fill(lamp, LAMP / 2, LIVING);
            } else {
                scene.outline(lamp, LAMP / 2, EDGE, STROKE);
            }
            (x, room) = (x + LAMP + BESIDE, room - LAMP - BESIDE);
        }
        let color = if lamp.is_some() { TEXT } else { MUTED };
        let text = scene.shortened(BODY, Face::Regular, &text, room);
        scene.text((x, y), BODY, Face::Regular, color, &text);
        height
    }
}

/// Enough for both states next to each other.
fn width_of_switch(scene: &mut Scene) -> i32 {
    let labels = [words::ALL_OFF, words::ALL_ON];
    let widths = labels.map(|label| scene.button_width(label));
    (2 * widths[0].max(widths[1])).max(SWITCH.0 + BESIDE + scene.button_width(state_name(false)))
}

/// The room says more than the device, and the search finds both.
fn place_of(one: &Kept) -> String {
    let origin = origin(one.kind, one.from());
    match one.room() {
        Some(room) => alloc::format!("{room}, {origin}"),
        None => origin,
    }
}

/// In the order of the list, then the values, then what is missing.
fn compare(one: &Part, other: &Part) -> core::cmp::Ordering {
    let rank = |part: &Part| match part {
        Part::Thing(..) => 0,
        Part::Value(..) => 1,
        Part::Missing(_) => 2,
    };
    match (one, other) {
        (Part::Thing(number, one), Part::Thing(other_number, other)) => {
            one.compare(*number, other, *other_number)
        }
        (Part::Value(number, _), Part::Value(other, _)) => number.cmp(other),
        _ => rank(one).cmp(&rank(other)),
    }
}
