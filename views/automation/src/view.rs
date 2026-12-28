//! Arranges the view: the things of each room below each other, with their
//! measured state and a switch where a person may use one.

use alloc::{borrow::Cow, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    field::Field,
    flow::{At, Flow},
    font::{Face, Fonts},
    icon::Icon,
    paint::{Item, Rect},
    scene::{Button, Drawn, Look, Scene as AnyScene},
    select::Choice,
    style::{
        AMBER, APART, BESIDE, BODY, BUTTON, DOT, EDGE, GAP, GROUND, HEADING, INSET, LINE, LIVING,
        MARGIN, MUTED, NEAR, RADIUS, ROW, SMALL, STROKE, SWITCH, TEXT,
    },
};
use evolos_protocol::{DevicesState, ThingKind};

use crate::{
    rooms::Room,
    state::{Action, Automation, Kept, Paired},
    words::{changed, explain, kind_name, origin, state_name},
};

type Scene<'a> = AnyScene<'a, Action>;

/// From this width on, the list has columns.
const WIDE: i32 = 860;
const LIST: i32 = 1040;
const STRIP: i32 = 60;
/// Shows whether a contact is on.
const LAMP: i32 = 12;
/// From the upper edge of a row to its first text.
const ABOVE: i32 = (ROW - BODY.1) / 2;

const INTRO: &str = "What your devices can switch and sense, sorted by room. EvolOS switches \
                     nothing here by itself.";
const RULES: &str = "If a device has a rule of its own for an output, switching it here stops that \
                     rule until the device starts again.";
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
        let items = self.draw(fonts, whole);
        if self.settle_focus() {
            return self.draw(fonts, whole);
        }
        items
    }

    fn draw(&mut self, fonts: &mut Fonts, whole: Rect) -> Vec<Item> {
        let mut scene = Scene::new(fonts, whole);
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        scene.fill(whole, 0, GROUND);
        if self.things.is_empty() {
            self.draw_nothing(&mut scene, whole);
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
                 What it can switch and sense then appears here.",
                Some(devices),
            ),
            (_, _, Paired::NothingAccepted) => (
                "Nothing accepted yet",
                "Open the page of a device and select \"Use these functions\". What it can switch \
                 and sense then appears here.",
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
        let width = 480.min(whole.width - 2 * MARGIN).max(1);
        let at = At::new((whole.width - width) / 2, whole.height * 3 / 10, width);
        let mut flow = Flow::new(at);
        flow.add(|at| scene.empty(at, title, text, button.as_slice()));
        flow.add(|at| self.draw_unanswered(scene, at));
    }

    fn draw_list(&mut self, scene: &mut Scene, whole: Rect) {
        if self.rooms.is_none() {
            self.rooms = Some(self.sorted());
        }
        let width = LIST.min(whole.width - 2 * MARGIN).max(1);
        let at = At::new((whole.width - width) / 2, MARGIN, width);
        let mut search = take(&mut self.search);
        let mut head = Flow::new(at);
        head.add(|at| scene.heading(at, 1, "Automation"));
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
        scene.scroll(area, width, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_intro(scene, at));
            flow.add(|at| self.draw_rooms(scene, at));
            flow.height()
        });
        self.list = scroll;
    }

    /// What holds for all of them.
    fn draw_intro(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        flow.add(|at| self.draw_unanswered(scene, at));
        let alert = match self.devices {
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
        flow.add(|at| scene.note(at, INTRO));
        if self.devices == DevicesState::Active {
            flow.near(|at| scene.note(at, RULES));
        }
        flow.height()
    }

    /// The cell with the things ended before it could answer.
    fn draw_unanswered(&self, scene: &mut Scene, at: At) -> i32 {
        if self.unanswered.is_empty() {
            return 0;
        }
        let names = self.unanswered.join(", ");
        let text = alloc::format!(
            "Automation started again before it had an answer. Nobody knows whether this was \
             switched: {names}."
        );
        scene.alert(at, Tone::Warning, "", &text)
    }

    fn draw_rooms(&self, scene: &mut Scene, at: At) -> i32 {
        let rooms = self.rooms.as_deref().unwrap_or_default();
        if rooms.is_empty() {
            return scene.empty(at, "Nothing fits", "Change the search.", &[]);
        }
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
        for (index, room) in rooms.iter().enumerate() {
            if index > 0 {
                y += APART;
            }
            y += self.draw_room_name(scene, At { y, ..at }, room, rooms.len() == 1);
            for &number in &room.things {
                if let Some(one) = self.things.get(&number) {
                    y += self.draw_thing(scene, At { y, ..at }, number, one, &columns);
                }
            }
        }
        y - at.y
    }

    fn draw_room_name(&self, scene: &mut Scene, at: At, room: &Room, is_only: bool) -> i32 {
        let (place, width) = ((at.x, at.y), at.width);
        let name = match &room.name {
            Some(name) => name,
            None if is_only => "",
            None => "Without a room",
        };
        let mut height = 0;
        if !name.is_empty() {
            let name = scene.shortened(HEADING, Face::Bold, name, width);
            scene.text(place, HEADING, Face::Bold, TEXT, &name);
            height += HEADING.1;
        }
        if room.name.is_none() {
            let place = (place.0, place.1 + height);
            height += scene.paragraph(place, SMALL, Face::Regular, MUTED, NO_ROOM, width);
        }
        height += NEAR;
        scene.fill(Rect::new(at.x, at.y + height - 1, at.width, 1), 0, LINE);
        height
    }

    /// One row, with why its last wish did not work.
    fn draw_thing(
        &self,
        scene: &mut Scene,
        at: At,
        number: u32,
        one: &Kept,
        columns: &Columns,
    ) -> i32 {
        let note = self.note(number, one);
        let about = one.thing.about.as_str();
        let lines = if columns.more.is_some() {
            i32::from(note.is_some() || !about.is_empty())
        } else {
            1 + i32::from(!about.is_empty()) + i32::from(note.is_some())
        };
        let height = ROW + lines * SMALL.1;
        let row = Rect::new(at.x, at.y, at.width, height);
        // With thousands of things, only what can be seen is worth its time.
        let is_seen = !row.intersection(scene.clip).is_empty();
        self.draw_state(scene, (columns.state, at.y), number, one, is_seen);
        if is_seen {
            draw_texts(scene, at.y, one, columns, note, self.may_switch(&one.thing));
        }
        let mut height = height;
        if let Some(problem) = one.problem {
            let place = At::new(at.x + INSET, at.y + height, at.width - 2 * INSET);
            height += scene.alert(place, Tone::Warning, "", explain(problem)) + BESIDE;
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
        let thing = &one.thing;
        let may = self.may_switch(thing);
        let action = |on| may.then_some(Action::Switch(number, on));
        let at = At::new(x, y + (ROW - BUTTON) / 2, width);
        if !is_seen {
            // The keyboard also reaches what is scrolled away.
            let actions = match thing.reported {
                Some(on) => [action(!on), None],
                None => [action(false), action(true)],
            };
            for action in actions.into_iter().flatten() {
                scene.active(Rect::new(at.x, at.y, SWITCH.0, BUTTON), RADIUS, action);
            }
            return;
        }
        let is_output = thing.kind == ThingKind::Output;
        match thing.reported {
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
            None => _ = scene.text((x, y + ABOVE), BODY, Face::Regular, MUTED, "Not known"),
        }
    }

    /// What a person should know about the state, if there is something.
    fn note(&self, number: u32, one: &Kept) -> Option<(Cow<'static, str>, u32)> {
        let thing = &one.thing;
        if let Some(wish) = self.wish_for(number) {
            let text = match (wish.waits, wish.on) {
                (true, _) => "Waits for your answer",
                (_, true) => "Switching on",
                (_, false) => "Switching off",
            };
            return Some((text.into(), MUTED));
        }
        let text = match (self.devices, thing.reported, thing.desired) {
            (DevicesState::Passive, ..) => "With the active manager",
            // The list says it once for all of them.
            (DevicesState::Missing, ..) => return None,
            _ if !thing.is_reached => "The device is not reached",
            (_, None, _) => "There is no measurement now",
            (_, Some(false), Some(true)) => {
                return Some(("It should be on, but it is measured off".into(), AMBER));
            }
            (_, Some(true), Some(false)) => {
                return Some(("It should be off, but it is measured on".into(), AMBER));
            }
            _ => {
                if let Some(noticed) = thing.changed_elsewhere {
                    return Some((changed(noticed, self.now).into(), MUTED));
                }
                if thing.kind == ThingKind::Output && !thing.may_switch {
                    "Only to look at. The page of the device says why"
                } else {
                    return None;
                }
            }
        };
        Some((text.into(), MUTED))
    }
}

fn draw_texts(
    scene: &mut Scene,
    y: i32,
    one: &Kept,
    columns: &Columns,
    note: Option<(Cow<str>, u32)>,
    may_switch: bool,
) {
    let thing = &one.thing;
    let about = (!thing.about.is_empty()).then_some((thing.about.as_str(), MUTED));
    let (x, width) = columns.name;
    let name = scene.shortened(BODY, Face::Bold, &one.name, width);
    scene.text((x, y + ABOVE), BODY, Face::Bold, TEXT, &name);
    let mut small = |(x, width), line, (text, color): (&str, u32)| {
        let text = scene.shortened(SMALL, Face::Regular, text, width);
        let y = y + ABOVE + BODY.1 + line * SMALL.1;
        scene.text((x, y), SMALL, Face::Regular, color, &text);
    };
    let note = note.as_ref().map(|(text, color)| (text.as_ref(), *color));
    let Some([from, kind]) = columns.more else {
        let origin = origin(thing.kind, &thing.from);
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
        let is_choice = thing.reported.is_none() && may_switch;
        let shift = if is_choice { NEAR } else { 0 };
        let (x, width) = columns.state;
        let text = scene.shortened(SMALL, Face::Regular, text, width);
        let place = (x, y + ABOVE + BODY.1 + shift);
        scene.text(place, SMALL, Face::Regular, color, &text);
    }
    for ((x, width), text) in [(from, thing.from.as_str()), (kind, kind_name(thing.kind))] {
        let text = scene.shortened(BODY, Face::Regular, text, width);
        scene.text((x, y + ABOVE), BODY, Face::Regular, MUTED, &text);
    }
}

fn columns(scene: &mut Scene, at: At) -> Columns {
    /// In percent. The rest is for the state.
    const SHARES: [i32; 3] = [30, 17, 11];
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
