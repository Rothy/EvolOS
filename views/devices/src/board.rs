//! What is connected to a device, as on a workbench: the chip with its screen
//! in the middle, what it senses on the left, what it switches on the right.

use alloc::{borrow::Cow, format, string::String, vec::Vec};
use evolos_device::{Kind, Right};
use evolos_elements::{
    flow::{At, Flow},
    font::Face,
    icon::Icon,
    paint::Rect,
    scene::{Button, Look, Scene as AnyScene},
    style::{
        AMBER, BESIDE, BODY, BUTTON, EDGE, GAP, ICON, INSET, LIVING, MARGIN, MUTED, NEAR, RADIUS,
        RAISED_MORE, SMALL, STROKE, TEXT,
    },
};
use evolos_protocol::{FunctionInfo, Harm, PartInfo};

use crate::{
    Action,
    state::{Device, is_bus, is_output},
    words::{address, count, measured},
};

type Scene<'a> = AnyScene<'a, Action>;

/// From this width on, there is room on both sides of the chip.
const WIDE: i32 = 860;
const CHIP: i32 = 296;
/// Of the wire between the chip and a lamp.
const WIRE: i32 = 28;
const LAMP: i32 = 12;
/// A leg of the chip.
const LEG: (i32, i32) = (6, 14);
/// Dark, as a screen that is off.
const GLASS: u32 = 0x06_0B0C;
/// The names of parts that show something.
const SCREENS: [&str; 1] = ["SSD1306"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

/// Something at the end of a wire.
struct Entry<'a> {
    name: &'a str,
    state: &'static str,
    color: u32,
    is_on: bool,
    /// Opens what a person can say about it.
    action: Option<Action>,
    /// Without an action if it cannot be used now.
    button: Option<(&'static str, Option<Action>)>,
    /// What it measures.
    values: Vec<String>,
    texts: Vec<Cow<'a, str>>,
}

pub(crate) fn is_screen(part: &PartInfo) -> bool {
    SCREENS.contains(&part.part.name.as_str())
}

/// Everything connected to the device. Returns the height.
pub(crate) fn draw(scene: &mut Scene, at: At, device: &Device) -> i32 {
    let functions = || device.functions.iter().enumerate();
    let mut left = Vec::new();
    for (place, info) in functions().filter(|(_, info)| !is_output(&info.function)) {
        left.push(entry(device, place, info));
        if is_bus(&info.function) {
            let parts = device.parts.iter().filter(|part| !is_screen(part));
            left.extend(parts.map(of_part));
        }
    }
    let right: Vec<Entry> = functions()
        .filter(|(_, info)| is_output(&info.function))
        .map(|(place, info)| entry(device, place, info))
        .collect();
    let nothing = match (device.functions.is_empty(), device.changed.is_some()) {
        (true, true) => "Nothing here is accepted yet.",
        (true, false) => "Nothing is described yet.",
        _ => "",
    };
    if at.width >= WIDE && nothing.is_empty() {
        return draw_wide(scene, at, device, &left, &right);
    }
    let mut flow = Flow::new(at);
    flow.add(|at| draw_chip(scene, Rect::new(at.x, at.y, at.width, 0), device));
    if !nothing.is_empty() {
        flow.add(|at| scene.note(at, nothing));
    }
    for (title, entries) in [("Sensors", left), ("Switches", right)] {
        if entries.is_empty() {
            continue;
        }
        flow.add(|at| scene.heading(at, 3, title));
        for entry in &entries {
            flow.near(|at| draw_entry(scene, at, entry, Side::Right).0);
        }
    }
    flow.height()
}

fn draw_wide(scene: &mut Scene, at: At, device: &Device, left: &[Entry], right: &[Entry]) -> i32 {
    let side = (at.width - CHIP) / 2 - WIRE;
    let chip = Rect::new(at.x + side + WIRE, at.y, CHIP, 0);
    let mut height = 0;
    let mut wires = Vec::new();
    let sides = [
        (Side::Left, at.x, left, "Sensors", "It senses nothing."),
        (
            Side::Right,
            chip.right() + WIRE,
            right,
            "Switches",
            "It switches nothing.",
        ),
    ];
    for (side_of, x, entries, title, nothing) in sides {
        let mut flow = Flow::new(At::new(x, at.y, side));
        flow.add(|at| {
            // Above the texts, not above the lamps.
            let shift = if side_of == Side::Right {
                LAMP + BESIDE
            } else {
                0
            };
            scene.heading(At::new(at.x + shift, at.y, at.width - shift), 3, title)
        });
        if entries.is_empty() {
            flow.near(|at| {
                let shift = if side_of == Side::Right {
                    LAMP + BESIDE
                } else {
                    0
                };
                scene.note(At::new(at.x + shift, at.y, at.width - shift), nothing)
            });
        }
        for entry in entries {
            flow.add(|at| {
                let (height, middle) = draw_entry(scene, at, entry, side_of);
                wires.push((side_of, middle, entry.color));
                height
            });
        }
        height = height.max(flow.height());
    }
    let chip = Rect { height, ..chip };
    let height = height.max(draw_chip(scene, chip, device));
    for (side, y, color) in wires {
        let (from, to, leg) = match side {
            Side::Left => (chip.x - WIRE, chip.x, chip.x - LEG.0 / 2),
            Side::Right => (chip.right(), chip.right() + WIRE, chip.right() - LEG.0 / 2),
        };
        scene.line((from, y), (to, y), STROKE, color);
        scene.fill(Rect::new(leg, y - LEG.1 / 2, LEG.0, LEG.1), 2, EDGE);
    }
    height
}

/// The chip is at least as high as `rect`. Returns its height.
fn draw_chip(scene: &mut Scene, rect: Rect, device: &Device) -> i32 {
    let info = &device.info;
    let screen = device.parts.iter().find(|part| is_screen(part));
    let picture = device.picture.as_ref();
    let room = (rect.width - 2 * MARGIN).max(1);
    let (width, height) = picture.map_or((128, 64), |one| (one.width.into(), one.height.into()));
    let scale = (room / width).clamp(1, 2);
    let glass = (width * scale, height * scale);
    let has_screen = screen.is_some() || picture.is_some();
    let mut needed = MARGIN + BODY.1 + MARGIN;
    if has_screen {
        needed += glass.1 + 2 * NEAR + SMALL.1 + GAP;
    }
    let chip = Rect {
        height: rect.height.max(needed),
        ..rect
    };
    scene.fill(chip, RADIUS, RAISED_MORE);
    scene.outline(chip, RADIUS, EDGE, 1);

    let mut y = chip.y + (chip.height - needed) / 2 + MARGIN;
    let name = match info.chip.as_str() {
        "" => "Not known yet",
        chip => chip,
    };
    let name = scene.shortened(BODY, Face::Bold, name, room - ICON - BESIDE);
    let words = scene.fonts.width(BODY.style(Face::Bold), &name) as i32 + 1;
    let x = chip.x + (chip.width - words - ICON - BESIDE) / 2;
    scene.icon((x, y + (BODY.1 - ICON) / 2), Icon::Chip, MUTED);
    scene.text((x + ICON + BESIDE, y), BODY, Face::Bold, TEXT, &name);
    if !has_screen {
        return chip.height;
    }
    y += BODY.1 + GAP;
    let frame = Rect::new(
        chip.x + (chip.width - glass.0) / 2 - NEAR,
        y,
        glass.0 + 2 * NEAR,
        glass.1 + 2 * NEAR,
    );
    scene.fill(frame, NEAR, GLASS);
    if let Some(picture) = picture {
        picture.draw(scene, (frame.x + NEAR, frame.y + NEAR), scale);
    }
    let text = match screen {
        None => "Screen".into(),
        Some(PartInfo { part, .. }) if part.works => format!("Screen {}", part.name),
        Some(PartInfo { part, .. }) => format!("Screen {}, no driver yet", part.name),
    };
    let words = scene.fonts.width(SMALL.style(Face::Regular), &text) as i32;
    let place = (chip.x + (chip.width - words) / 2, frame.bottom());
    scene.text(place, SMALL, Face::Regular, MUTED, &text);
    chip.height
}

/// Returns the height, and where the wire begins.
fn draw_entry(scene: &mut Scene, at: At, entry: &Entry, side: Side) -> (i32, i32) {
    let middle = at.y + BUTTON / 2;
    let space = LAMP + BESIDE;
    let (lamp, text) = match side {
        Side::Left => (at.x + at.width - LAMP, at.x),
        Side::Right => (at.x, at.x + space),
    };
    let lamp = Rect::new(lamp, middle - LAMP / 2, LAMP, LAMP);
    if entry.is_on {
        scene.fill(lamp, LAMP / 2, entry.color);
    } else {
        scene.outline(lamp, LAMP / 2, entry.color, STROKE);
    }
    let inner = At::new(text, at.y, at.width - space);
    let mut right = inner.x + inner.width;
    if let Some((label, action)) = entry.button {
        let button = Button::new(action, label, Look::Outlined);
        let width = scene.width_of(&button);
        right -= width;
        scene.buttons(At::new(right, at.y, width), &[button]);
        right -= INSET;
    }
    let y = at.y + (BUTTON - BODY.1) / 2;
    if !entry.state.is_empty() {
        right -= scene.fonts.width(BODY.style(Face::Regular), entry.state) as i32 + 1;
        let color = if entry.is_on { LIVING } else { MUTED };
        scene.text((right, y), BODY, Face::Regular, color, entry.state);
        right -= INSET;
    }
    let room = (right - inner.x).max(0);
    if let Some(action) = entry.action {
        let name = Rect::new(inner.x - 8, at.y, room + 8, BUTTON);
        if scene.active(name, RADIUS, action) {
            scene.fill(name, RADIUS, RAISED_MORE);
        }
    }
    let name = scene.shortened(BODY, Face::Bold, entry.name, room);
    scene.text((inner.x, y), BODY, Face::Bold, TEXT, &name);
    let mut flow = Flow::new(At {
        y: at.y + BUTTON,
        ..inner
    });
    for value in &entry.values {
        flow.near(|at| scene.body(at, value));
    }
    for text in &entry.texts {
        flow.near(|at| scene.note(at, text));
    }
    (BUTTON + flow.height(), middle)
}

fn entry<'a>(device: &'a Device, place: usize, info: &'a FunctionInfo) -> Entry<'a> {
    let is_bus = is_bus(&info.function);
    let (state, color) = match info.on {
        Some(true) => ("On", LIVING),
        Some(false) => ("Off", EDGE),
        None if is_bus => ("", EDGE),
        None => ("Not known", AMBER),
    };
    let button = is_output(&info.function).then(|| {
        let on = info.on != Some(true);
        let is_there = device.info.is_connected && device.changed.is_none();
        let may = is_there && device.info.rights.control;
        let label = if on { "Turn on" } else { "Turn off" };
        (label, may.then_some(Action::Switch(place, on)))
    });
    let mut texts = Vec::new();
    if let Kind::Bus { clock } = info.function.kind {
        let pins = format!("I2C bus at pins {} and {clock}", info.function.pin);
        let found = match device.parts.len() {
            _ if !device.info.rights.has(Right::Observe) || device.details.is_none() => pins,
            0 => format!("{pins}, no known part found"),
            number => format!("{pins}, {}", count(number as u64, "part")),
        };
        texts.push(found.into());
    }
    let said = said(info);
    if !is_bus || !info.said.about.is_empty() {
        texts.push(said);
    }
    Entry {
        name: &info.function.name,
        state,
        color,
        is_on: info.on == Some(true),
        action: Some(Action::Details(place)),
        button,
        values: Vec::new(),
        texts,
    }
}

fn of_part(info: &PartInfo) -> Entry<'_> {
    let part = &info.part;
    let sure = if part.certain { "" } else { ", probably" };
    Entry {
        name: &part.name,
        state: if part.works { "Works" } else { "No driver yet" },
        color: if part.works { LIVING } else { EDGE },
        is_on: part.works,
        action: None,
        button: None,
        values: info.values.iter().map(measured).collect(),
        texts: Vec::from([format!("Address {}{sure}", address(part.address)).into()]),
    }
}

/// What a person said, which the device cannot know.
fn said(info: &FunctionInfo) -> Cow<'_, str> {
    let about = info.said.about.as_str();
    let is_harmful = info.said.harm == Harm::Possible;
    match (about, is_harmful) {
        ("", false) => "Say what is connected here".into(),
        ("", true) => "You said: can do harm".into(),
        (about, false) => format!("You said: {about}").into(),
        (about, true) => format!("You said: {about}, can do harm").into(),
    }
}

/// What a screen shows, one bit for each dot, row by row.
pub(crate) struct Shown {
    pub width: u16,
    pub height: u16,
    pub dots: Vec<u8>,
}

impl Shown {
    pub fn size(&self) -> usize {
        usize::from(self.width).div_ceil(8) * usize::from(self.height)
    }

    fn is_lit(&self, x: i32, y: i32) -> bool {
        let line = usize::from(self.width).div_ceil(8);
        let byte = self.dots.get(y as usize * line + x as usize / 8);
        byte.is_some_and(|byte| byte & (0x80 >> (x % 8)) != 0)
    }

    /// Dots next to each other become one line, so there is less to draw.
    fn draw(&self, scene: &mut Scene, (left, top): (i32, i32), scale: i32) {
        let width = i32::from(self.width);
        for y in 0..self.height.into() {
            let mut x = 0;
            while x < width {
                let start = x;
                while x < width && self.is_lit(x, y) {
                    x += 1;
                }
                if x > start {
                    let place = (left + start * scale, top + y * scale);
                    let line = Rect::new(place.0, place.1, (x - start) * scale, scale);
                    scene.fill(line, 0, TEXT);
                }
                x += 1;
            }
        }
    }
}

/// So that a text can be found in the list of what a device has.
pub(crate) fn part_names(device: &Device) -> impl Iterator<Item = &str> {
    device.parts.iter().map(|part| part.part.name.as_str())
}
