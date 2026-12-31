//! Arranges the view: the things of each room below each other, with their
//! measured state and a switch where a person may use one.

use alloc::{borrow::Cow, string::String, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    field::Field,
    flow::{At, Flow, Stop},
    font::{Face, Fonts},
    icon::Icon,
    paint::{Item, Rect},
    scene::{Button, Drawn, Look, Scene as AnyScene},
    select::Choice,
    style::{
        AMBER, APART, BESIDE, BODY, BUTTON, DOT, EDGE, GAP, GROUND, HEADING, INSET, LINE, LIVING,
        MARGIN, MUTED, NEAR, RADIUS, ROW, SMALL, STROKE, SWITCH, TEXT, TITLE,
    },
};
use evolos_protocol::{ControlProblem, DevicesState, ThingKind};

use crate::{
    apart::{MOVED, NOT_ALLOWED, Runs},
    groups::{
        GroupStep,
        words::{GO_ON, NEW, list},
    },
    net::{Step, TO_NET},
    rooms::Room,
    state::{Action, Automation, Paired},
    things::Kept,
    words::{
        FORGET, FORGOTTEN, UNREADABLE, UPDATE, UPDATE_OR_RUN_THERE, age, answered, explain,
        explain_lost, fault, kind_name, origin, state_name,
    },
};

pub(crate) type Scene<'a> = AnyScene<'a, Action>;

/// From this width on, the list has columns.
pub(crate) const WIDE: i32 = 920;
pub(crate) const LIST: i32 = 1040;
pub(crate) const STRIP: i32 = 60;
/// Shows whether a contact is on.
pub(crate) const LAMP: i32 = 12;
/// So many things are named that Automation lost, the others are counted.
const MOST_LOST: usize = 5;
/// From the upper edge of a row to its first text.
const ABOVE: i32 = (ROW - BODY.1) / 2;

const INTRO: &str = "The outputs and contacts of your devices, sorted by room. What EvolOS \
                     switches by itself is in the net.";
const RULES: &str = "If a device has a rule of its own for an output, switching it here stops that \
                     rule until the device starts again.";
const NOT_KNOWN: &str = "Not known";
/// Where the states are, if this EvolOS has none.
pub(crate) const WITH_OTHER: &str = "With the other EvolOS";
pub(crate) const WITH_ACTIVE: &str = "With the active manager";
const NO_ROOM: &str = "Give a device a tag such as \"Room: Kitchen\", and its things move there.";

/// Left edge and width of the columns.
struct Columns {
    name: (i32, i32),
    /// Without enough width, the name is above everything else.
    more: Option<[(i32, i32); 2]>,
    state: (i32, i32),
}

impl Automation {
    pub fn view(&mut self, fonts: &mut Fonts, (width, height): (i32, i32)) -> Vec<Item> {
        let whole = Rect::new(0, 0, width, height);
        self.give_focus_back();
        let items = self.draw(fonts, whole);
        // Both have to happen.
        if self.settle_focus() | self.show_group() {
            return self.draw(fonts, whole);
        }
        items
    }

    fn draw(&mut self, fonts: &mut Fonts, whole: Rect) -> Vec<Item> {
        let mut scene = Scene::new(fonts, whole);
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        scene.fill(whole, 0, GROUND);
        if self.is_net_shown() {
            self.draw_net(&mut scene, whole);
        } else if self.is_empty() {
            self.draw_nothing(&mut scene, whole);
        } else if self.is_choosing() {
            self.draw_choice(&mut scene, whole);
        } else {
            self.draw_list(&mut scene, whole);
        }
        draw_close(&mut scene, whole);
        let Drawn { items, hits, stops } = scene.finish();
        (self.hits, self.stops) = (hits, stops);
        items
    }

    /// Says what is missing, and what a person can do about it.
    fn draw_nothing(&self, scene: &mut Scene, whole: Rect) {
        let cells = (Action::ShowCells, "Show the cells");
        let devices = (Action::ShowDevices, "Show devices");
        let width = 480.min(whole.width - 2 * MARGIN).max(1);
        let at = At::new((whole.width - width) / 2, whole.height * 3 / 10, width);
        if self.is_there && self.is_apart() {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_nothing_apart(scene, at));
            flow.add(|at| self.draw_unanswered(scene, at));
            flow.add(|at| self.draw_unreadable(scene, at));
            return;
        }
        let (title, text, button) = match (self.is_there, self.devices, self.paired) {
            (false, ..) => (
                "Automation is starting",
                "If this takes long, look at the cells. There you can start one again that has \
                 failed.",
                Some(cells),
            ),
            (_, DevicesState::Missing, _) => (
                "Waiting for your devices",
                "Device management has not answered yet. If this takes long, look at the cells.",
                Some(cells),
            ),
            (_, DevicesState::Passive, _) => (
                "Nothing to show yet",
                "This EvolOS keeps a copy for its unit. Pair devices and accept their functions on \
                 the active manager.",
                None,
            ),
            (_, _, Paired::Nothing) => (
                "No devices yet",
                "Connect a microcontroller with EvolOS Embedded to this PC by USB and pair it. \
                 Its outputs and contacts then appear here.",
                Some(devices),
            ),
            (_, _, Paired::NothingConnected) => (
                "Nothing connected yet",
                "Open the page of a device, turn on \"Change the setup\" and select \"Add a \
                 connection\". Its outputs and contacts then appear here.",
                Some(devices),
            ),
            (_, _, Paired::NothingAccepted) => (
                "Nothing accepted yet",
                "Open the page of a device and select \"Use these functions\". Its outputs and \
                 contacts then appear here.",
                Some(devices),
            ),
            (_, _, Paired::Accepted) => (
                "Nothing to switch yet",
                "Your devices have no outputs and no contacts. Open the page of a device to add \
                 one.",
                Some(devices),
            ),
        };
        let button = button.map(|(action, label)| Button::new(Some(action), label, Look::Outlined));
        let mut flow = Flow::new(at);
        flow.add(|at| scene.empty(at, title, text, button.as_slice()));
        flow.add(|at| self.draw_unanswered(scene, at));
        flow.add(|at| self.draw_unreadable(scene, at));
    }

    fn draw_list(&mut self, scene: &mut Scene, whole: Rect) {
        if self.shown.is_none() {
            self.shown = Some(self.sorted());
        }
        let width = LIST.min(whole.width - 2 * MARGIN).max(1);
        let at = At::new((whole.width - width) / 2, MARGIN, width);
        let mut search = take(&mut self.search);
        let mut head = Flow::new(at);
        head.add(|at| scene.heading(at, 1, "Automation"));
        let mut buttons = Vec::new();
        if self.may_change_groups() {
            let (step, label) = if self.has_choice_aside() {
                (GroupStep::GoOn, GO_ON)
            } else {
                (GroupStep::New, NEW)
            };
            buttons.push(Button::new(
                Some(Action::Group(step)),
                label,
                Look::Outlined,
            ));
        }
        let show = Some(Action::Net(Step::ToNet));
        buttons.push(Button::new(show, TO_NET, Look::Outlined));
        let own = buttons.iter().map(|one| scene.width_of(one) + BESIDE);
        let own = own.sum::<i32>() - BESIDE;
        // Beside the title, but not below the button that closes the view.
        let title = scene.fonts.width(TITLE.style(Face::Bold), "Automation") as i32 + GAP;
        let right = (at.x + width).min(whole.width - STRIP);
        let mut place = At::new(right - own, at.y, own);
        if at.x + title > place.x {
            head.near(|at| {
                place = at;
                scene.measure(|scene| scene.buttons(at, &buttons))
            });
        }
        head.add(|at| {
            let field = Field {
                placeholder: "Search by name, room or device",
                ..Field::default()
            };
            scene.field(at, &field, &mut search, Some(Action::Search))
        });
        self.search = search;
        let top = at.y + head.height() + NEAR;
        // On a tiny screen, everything scrolls out of the way instead.
        let area = Rect::new(0, top, whole.width, (whole.height - top).max(ROW));
        let mut scroll = take(&mut self.list);
        let cards = self.shown_cards();
        // What needs a person comes first, and then the groups.
        let count = cards.iter().take_while(|card| card.needs_person()).count();
        let (urgent, others) = cards.split_at(count);
        let groups = self.shown_groups();
        scene.scroll(area, width, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_alerts(scene, at));
            flow.add(|at| self.draw_cards(scene, at, urgent));
            flow.add(|at| self.draw_groups(scene, at, &groups));
            flow.add(|at| self.draw_cards(scene, at, others));
            if !self.things.is_empty() {
                flow.add(|at| self.draw_intro(scene, at));
                flow.add(|at| self.draw_rooms(scene, at));
            }
            flow.height()
        });
        self.list = scroll;
        // The keyboard comes to them after the list, like to the button that closes.
        scene.buttons(place, &buttons);
    }

    /// What is wrong with all of them.
    fn draw_alerts(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        flow.add(|at| self.draw_unanswered(scene, at));
        flow.add(|at| self.draw_unreadable(scene, at));
        let alert = match self.devices {
            _ if self.is_apart() => {
                flow.add(|at| self.draw_apart(scene, at));
                None
            }
            DevicesState::Missing => Some((
                Tone::Warning,
                "Device management has not told everything yet. Until then, nothing can be \
                 switched here.",
            )),
            DevicesState::Passive => Some((
                Tone::Info,
                "This EvolOS keeps a copy for its unit. See and switch your things on the active \
                 manager.",
            )),
            DevicesState::Active => None,
        };
        if let Some((tone, text)) = alert {
            flow.add(|at| scene.alert(at, tone, "", text));
        }
        if self.things.has_ignored {
            let text = "There is more than this list can show. Some things are missing here.";
            flow.add(|at| scene.alert(at, Tone::Warning, "", text));
        }
        flow.height()
    }

    /// What holds for all outputs and contacts.
    fn draw_intro(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        flow.add(|at| scene.note(at, INTRO));
        if self.devices == DevicesState::Active {
            flow.near(|at| scene.note(at, RULES));
        }
        flow.height()
    }

    /// Usually, somebody went back to an older EvolOS, so forgetting is the last way.
    fn draw_unreadable(&self, scene: &mut Scene, at: At) -> i32 {
        if !self.is_unreadable {
            return 0;
        }
        let ask =
            |is_asked, label, look| Button::new(Some(Action::AskToForget(is_asked)), label, look);
        let forget = Button::new(Some(Action::Forget), "Forget it", Look::Danger);
        let (title, text, buttons) = if self.is_asked_to_forget {
            let keep = ask(false, "Keep it", Look::Outlined);
            (FORGET, FORGOTTEN, Vec::from([keep, forget]))
        } else if matches!(self.runs, Runs::Here) {
            let start = ask(true, "Start over", Look::Outlined);
            (UNREADABLE, UPDATE, Vec::from([start]))
        } else {
            (UNREADABLE, UPDATE_OR_RUN_THERE, Vec::new())
        };
        let mut flow = Flow::new(at);
        flow.add(|at| scene.alert(at, Tone::Warning, title, text));
        flow.near(|at| scene.buttons(at, &buttons));
        flow.height()
    }

    /// The cell with the things ended before it could answer.
    fn draw_unanswered(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        for problem in [
            ControlProblem::Unconfirmed,
            ControlProblem::Declined,
            ControlProblem::Busy,
        ] {
            let lost = self.unanswered.iter().filter(|(one, _)| *one == problem);
            let names: Vec<String> = lost.map(|(_, name)| name.clone()).collect();
            if !names.is_empty() {
                let (first, more) = names.split_at(names.len().min(MOST_LOST));
                let text = explain_lost(problem, &list(first, more.len()));
                flow.add(|at| scene.alert(at, Tone::Warning, "", &text));
            }
        }
        flow.height()
    }

    fn draw_rooms(&self, scene: &mut Scene, at: At) -> i32 {
        let Some(shown) = self.shown.as_ref().filter(|shown| !shown.rooms.is_empty()) else {
            return scene.empty(at, "Nothing fits", "Change the search.", &[]);
        };
        let columns = columns(scene, at);
        let mut y = at.y;
        if let Some([from, kind]) = columns.more {
            let titles = [
                (columns.name, "Name"),
                (from, "From"),
                (kind, "Kind"),
                (columns.state, "State"),
            ];
            for ((x, _), title) in titles {
                scene.text((x, y), SMALL, Face::Regular, MUTED, title);
            }
            y += SMALL.1 + GAP;
        }
        for (index, room) in shown.rooms.iter().enumerate() {
            if index > 0 {
                y += APART;
            }
            y += self.draw_room_name(scene, At { y, ..at }, room, shown.rooms.len() == 1);
            for &number in &shown.numbers[room.places.clone()] {
                if let Some(one) = self.things.get(number) {
                    y += self.draw_thing(scene, At { y, ..at }, number, one, &columns);
                }
            }
        }
        y - at.y
    }

    fn draw_room_name(&self, scene: &mut Scene, at: At, room: &Room, is_only: bool) -> i32 {
        let (place, width) = ((at.x, at.y), at.width);
        let own = room.name(self);
        let name = own.or((!is_only).then_some("Without a room"));
        let mut height = 0;
        if let Some(name) = name {
            if is_seen(scene, Rect::new(at.x, at.y, width, HEADING.1)) {
                let name = scene.shortened(HEADING, Face::Bold, name, width);
                scene.text(place, HEADING, Face::Bold, TEXT, &name);
            }
            height += HEADING.1;
        }
        if own.is_none() {
            let place = (place.0, place.1 + height);
            height += scene.paragraph(place, SMALL, Face::Regular, MUTED, NO_ROOM, width);
        }
        height += NEAR;
        scene.fill(Rect::new(at.x, at.y + height - 1, at.width, 1), 0, LINE);
        height
    }

    /// One row, with why its last wish did not work. A note comes and goes with each
    /// measurement, so there is always room for it. Otherwise, all rows below would
    /// move while somebody reads or clicks.
    fn draw_thing(
        &self,
        scene: &mut Scene,
        at: At,
        number: u32,
        one: &Kept,
        columns: &Columns,
    ) -> i32 {
        let lines = if columns.more.is_some() {
            1
        } else {
            2 + i32::from(!one.about().is_empty())
        };
        let height = ROW + lines * SMALL.1;
        let is_seen = is_seen(scene, Rect::new(at.x, at.y, at.width, height));
        self.draw_state(scene, (columns.state, at.y), number, one, is_seen);
        if is_seen {
            let note = self.note(number, one);
            draw_texts(scene, at.y, one, columns, note, self.may_switch(one));
        }
        let mut height = height;
        if let Some(problem) = one.problem {
            let place = At::new(at.x + INSET, at.y + height, at.width - 2 * INSET);
            let text = match (problem, &self.runs) {
                (ControlProblem::Passive, Runs::Elsewhere { .. }) => MOVED,
                (ControlProblem::NotAllowed, Runs::With { .. }) => NOT_ALLOWED,
                _ => explain(problem),
            };
            height += scene.alert(place, Tone::Warning, "", text) + BESIDE;
        }
        scene.fill(Rect::new(at.x, at.y + height - 1, at.width, 1), 0, LINE);
        height
    }

    /// The measured state. If a person may switch it, it is the switch as well.
    fn draw_state(
        &self,
        scene: &mut Scene,
        ((x, width), y): ((i32, i32), i32),
        number: u32,
        one: &Kept,
        is_seen: bool,
    ) {
        let may = self.may_switch(one);
        let action = |on| may.then_some(Action::Switch(number, on));
        let at = At::new(x, y + (ROW - BUTTON) / 2, width);
        if !may {
            self.keep_focus(scene, at, number);
        }
        if !is_seen {
            // The keyboard also reaches what is scrolled away.
            let actions = match one.reported {
                Some(on) => [action(!on), None],
                None => [action(false), action(true)],
            };
            for action in actions.into_iter().flatten() {
                scene.active(Rect::new(at.x, at.y, SWITCH.0, BUTTON), RADIUS, action);
            }
            return;
        }
        let is_output = one.kind == ThingKind::Output;
        match one.reported {
            Some(on) if is_output => _ = scene.switch(at, state_name(on), on, action(!on)),
            Some(on) => {
                let lamp = Rect::new(x + (SWITCH.0 - LAMP) / 2, y + (ROW - LAMP) / 2, LAMP, LAMP);
                if on {
                    scene.fill(lamp, LAMP / 2, LIVING);
                } else {
                    scene.outline(lamp, LAMP / 2, EDGE, STROKE);
                }
                let place = (x + SWITCH.0 + BESIDE, y + ABOVE);
                scene.text(place, BODY, Face::Regular, TEXT, state_name(on));
            }
            // A switch would claim that it is off.
            None if may => {
                let choices = [false, true].map(|on| Choice::new(state_name(on), action(on)));
                scene.segments(at, "", &choices, None);
            }
            None => _ = scene.text((x, y + ABOVE), BODY, Face::Regular, MUTED, NOT_KNOWN),
        }
    }

    /// If a switch cannot be used any more while the keyboard is there, its row stays
    /// a stop that does nothing. Otherwise, the next key would begin at the top.
    fn keep_focus(&self, scene: &mut Scene, at: At, number: u32) {
        let is_here = |focus: &Action| matches!(focus, Action::Switch(one, _) if *one == number);
        let Some(action) = self.focus.filter(is_here) else {
            return;
        };
        let word = scene.fonts.width(BODY.style(Face::Regular), NOT_KNOWN);
        // Not as high as a switch, because the note is right below it.
        let y = at.y + (BUTTON - BODY.1) / 2;
        let area = Rect::new(at.x, y, (word as i32 + 1).min(at.width), BODY.1);
        scene.outline(area.grown(3), RADIUS + 3, TEXT, STROKE);
        scene.stops.push(Stop {
            action,
            area,
            clip: scene.clip,
        });
    }

    /// What a person should know about the state, if there is something.
    fn note(&self, number: u32, one: &Kept) -> Option<(Cow<'static, str>, u32)> {
        if let Some(wish) = self.wish_for(number) {
            let text = match (wish.waits, wish.agreed, wish.on) {
                (true, ..) => "Waits for your answer",
                (_, Some(false), _) => "Nobody agreed",
                (.., true) => "Switching on",
                (.., false) => "Switching off",
            };
            return Some((text.into(), MUTED));
        }
        if self.waits_in_group(number) {
            return Some(("Waits for its turn".into(), MUTED));
        }
        match self.devices {
            DevicesState::Passive if matches!(self.runs, Runs::Elsewhere { .. }) => {
                return Some((WITH_OTHER.into(), MUTED));
            }
            DevicesState::Passive => return Some((WITH_ACTIVE.into(), MUTED)),
            // The list says it once for all of them.
            DevicesState::Missing => return None,
            DevicesState::Active => {}
        }
        if !one.is_reached {
            return Some(("The device is not reached".into(), MUTED));
        }
        if one.reported.is_none() {
            let Some(answer) = one.answer else {
                return Some(("There is no measurement now".into(), MUTED));
            };
            let (text, is_wanted) = answered(answer, self.now);
            return Some((text.into(), if is_wanted { MUTED } else { AMBER }));
        }
        if let Some(text) = fault(one, self.now) {
            return Some((text.into(), AMBER));
        }
        if let Some(text) = age(one, self.now) {
            return Some((text.into(), MUTED));
        }
        let only_shows = one.kind == ThingKind::Output && !one.may_switch;
        // The page here is only a copy then, without any rights.
        let text = match self.runs {
            Runs::With { .. } => "Only to look at. The active manager says why",
            _ => "Only to look at. The page of the device says why",
        };
        only_shows.then_some((text.into(), MUTED))
    }
}

/// With thousands of things, only what can be seen is worth its time.
pub(crate) fn is_seen(scene: &Scene, area: Rect) -> bool {
    !area.intersection(scene.clip).is_empty()
}

fn draw_texts(
    scene: &mut Scene,
    y: i32,
    one: &Kept,
    columns: &Columns,
    note: Option<(Cow<str>, u32)>,
    may_switch: bool,
) {
    let about = Some((one.about(), MUTED)).filter(|(about, _)| !about.is_empty());
    let (x, width) = columns.name;
    let name = scene.shortened(BODY, Face::Bold, one.name(), width);
    scene.text((x, y + ABOVE), BODY, Face::Bold, TEXT, &name);
    let mut small = |(x, width), line, (text, color): (&str, u32)| {
        let text = scene.shortened(SMALL, Face::Regular, text, width);
        let y = y + ABOVE + BODY.1 + line * SMALL.1;
        scene.text((x, y), SMALL, Face::Regular, color, &text);
    };
    let note = note.as_ref().map(|(text, color)| (text.as_ref(), *color));
    let Some([from, kind]) = columns.more else {
        let origin = origin(one.kind, one.from());
        let whole = columns.state.0 + columns.state.1 - x;
        let lines = [Some((origin.as_str(), MUTED)), about, note];
        for (line, text) in (0..).zip(lines.into_iter().flatten()) {
            small((x, whole), line, text);
        }
        return;
    };
    if let Some(about) = about {
        small(columns.name, 0, about);
    }
    if let Some((text, color)) = note {
        // A choice of both states is higher than the text beside it.
        let is_choice = one.reported.is_none() && may_switch;
        let shift = if is_choice { NEAR } else { 0 };
        let (x, width) = columns.state;
        let text = scene.shortened(SMALL, Face::Regular, text, width);
        let place = (x, y + ABOVE + BODY.1 + shift);
        scene.text(place, SMALL, Face::Regular, color, &text);
    }
    for ((x, width), text) in [(from, one.from()), (kind, kind_name(one.kind))] {
        let text = scene.shortened(BODY, Face::Regular, text, width);
        scene.text((x, y + ABOVE), BODY, Face::Regular, MUTED, &text);
    }
}

fn columns(scene: &mut Scene, at: At) -> Columns {
    /// In percent. The longest name of a device fits, and the rest is for the state
    /// and its longest note.
    const SHARES: [i32; 3] = [27, 24, 10];
    let left = at.x + INSET;
    let whole = (at.width - 2 * INSET).max(1);
    if at.width < WIDE {
        // Room for a switch, and for a choice of both states.
        let word = scene.button_width(state_name(false));
        let state = (2 * word).max(SWITCH.0 + BESIDE + word + DOT).min(whole);
        let name = (whole - state - BESIDE).max(0);
        return Columns {
            name: (left, name),
            more: None,
            state: (left + whole - state, state),
        };
    }
    let mut x = left;
    let [name, from, kind] = SHARES.map(|share| {
        let width = whole * share / 100;
        x += width;
        (x - width, width - GAP)
    });
    Columns {
        name,
        more: Some([from, kind]),
        state: (x, left + whole - x),
    }
}

fn draw_close(scene: &mut Scene, whole: Rect) {
    let place = (STRIP - BUTTON) / 2;
    let at = At::new(whole.width - place - BUTTON, place, BUTTON);
    let button = Button::new(Some(Action::Close), "", Look::Quiet).icon(Icon::Close);
    scene.buttons(at, &[button]);
}
