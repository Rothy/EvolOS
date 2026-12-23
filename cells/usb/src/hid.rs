//! Understands what keyboards and mice send. Every device describes its reports
//! itself, so there is no list of known devices.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    vec::Vec,
};
use evolos_protocol::{InputEvent, POSITION_MAX, keys};

/// Longest report that is supported, in bytes.
pub const MAX_REPORT: usize = 256;

/// Real devices need up to about 300. Each report can have up to 2048, so a
/// short description could otherwise use up all memory.
const MAX_FIELDS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// One bit for one key.
    Key(u8),
    /// The number of a pressed key, counted from this one.
    Keys(u8),
    Button(u8),
    X,
    Y,
    Wheel,
}

#[derive(Clone, Copy, Debug)]
struct Field {
    report: u8,
    /// Position in bits, including the number of the report.
    offset: usize,
    bits: usize,
    minimum: i32,
    maximum: i32,
    relative: bool,
    kind: Kind,
}

impl Field {
    fn value(&self, report: &[u8]) -> Option<i32> {
        let value = (0..self.bits).try_fold(0u32, |value, bit| {
            let place = self.offset + bit;
            let byte = *report.get(place / 8)?;
            Some(value | u32::from(byte >> (place % 8) & 1) << bit)
        })?;
        let unused = 32 - self.bits as u32;
        Some(if self.minimum < 0 {
            (value << unused) as i32 >> unused
        } else {
            value as i32
        })
    }

    fn is_valid(&self, value: i32) -> bool {
        (self.minimum..=self.maximum).contains(&value)
    }
}

/// One interface of a keyboard or a mouse.
#[derive(Default)]
pub struct Device {
    fields: Vec<Field>,
    /// The first byte of each report is its number.
    numbered: bool,
    longest: usize,
    /// What is held, for each report.
    keys: BTreeMap<u8, BTreeSet<u8>>,
    buttons: BTreeMap<u8, u32>,
    position: (u16, u16),
}

#[derive(Clone, Copy, Default)]
struct Globals {
    page: u32,
    minimum: i32,
    maximum: i32,
    /// The same bits as in `maximum`, for fields without a sign.
    large_maximum: u32,
    size: usize,
    count: usize,
    report: u8,
}

/// Usages of the fields of the next item, as ranges.
#[derive(Default)]
struct Locals {
    usages: Vec<(u32, u32)>,
    first: u32,
}

impl Locals {
    /// The last usage counts for all fields that remain.
    fn usage(&self, mut index: u32) -> u32 {
        for &(first, last) in &self.usages {
            let count = last.saturating_sub(first).saturating_add(1);
            if index < count {
                return first + index;
            }
            index -= count;
        }
        self.usages.last().map_or(0, |&(_, last)| last)
    }
}

const fn usage(page: u32, number: u32) -> u32 {
    page << 16 | number
}

const POINTER: u32 = usage(1, 1);
const MOUSE: u32 = usage(1, 2);
const KEYBOARD: u32 = usage(1, 6);
const KEYPAD: u32 = usage(1, 7);
const X: u32 = usage(1, 0x30);
const Y: u32 = usage(1, 0x31);
const WHEEL: u32 = usage(1, 0x38);
const KEY_PAGE: u32 = 7;
const BUTTON_PAGE: u32 = 9;

impl Device {
    /// Returns `None` for devices that are neither a keyboard nor a mouse, and
    /// for descriptions that make no sense.
    pub fn new(description: &[u8]) -> Option<Device> {
        const APPLICATION: u32 = 1;
        let mut device = Device::default();
        let mut globals = Globals::default();
        let mut saved = Vec::new();
        let mut locals = Locals::default();
        // What the surrounding collections are for.
        let mut purposes: Vec<u32> = Vec::new();
        let mut ends: BTreeMap<u8, usize> = BTreeMap::new();

        let mut rest = description;
        while let [prefix, after @ ..] = rest {
            if *prefix == 0xFE {
                let bytes = usize::from(*after.first()?);
                rest = after.get(bytes + 2..)?;
                continue;
            }
            let bytes = [0, 1, 2, 4][usize::from(prefix & 3)];
            let (data, after) = after.split_at_checked(bytes)?;
            rest = after;
            let mut whole = [0; 4];
            whole[..bytes].copy_from_slice(data);
            let value = u32::from_le_bytes(whole);
            let unused = 32 - 8 * bytes as u32;
            let signed = value.checked_shl(unused).map_or(0, |v| v as i32 >> unused);
            let full_usage = if bytes == 4 {
                value
            } else {
                usage(globals.page, value)
            };
            match prefix & 0xFC {
                0x04 => globals.page = value & 0xFFFF,
                0x14 => globals.minimum = signed,
                0x24 => (globals.maximum, globals.large_maximum) = (signed, value),
                0x74 => globals.size = value as usize,
                0x84 => {
                    globals.report = value as u8;
                    device.numbered = true;
                }
                0x94 => globals.count = value as usize,
                0xA4 => saved.push(globals),
                0xB4 => globals = saved.pop()?,

                0x08 => locals.usages.push((full_usage, full_usage)),
                0x18 => locals.first = full_usage,
                0x28 => locals.usages.push((locals.first, full_usage)),

                0xA0 => {
                    let outer = purposes.last().copied().unwrap_or(0);
                    purposes.push(if value == APPLICATION {
                        locals.usage(0)
                    } else {
                        outer
                    });
                    locals = Locals::default();
                }
                0xC0 => {
                    purposes.pop()?;
                    locals = Locals::default();
                }
                0x80 => {
                    let start = if device.numbered { 8 } else { 0 };
                    let end = ends.entry(globals.report).or_insert(start);
                    let bits = globals.size.checked_mul(globals.count)?;
                    let offset = *end;
                    *end = end.checked_add(bits)?;
                    if *end > MAX_REPORT * 8 {
                        return None;
                    }
                    device.longest = device.longest.max(end.div_ceil(8));
                    let purpose = purposes.last().copied().unwrap_or(0);
                    if (1..=32).contains(&globals.size) {
                        device.add(value, offset, purpose, globals, &locals);
                    }
                    if device.fields.len() > MAX_FIELDS {
                        return None;
                    }
                    locals = Locals::default();
                }
                0x90 | 0xB0 => locals = Locals::default(),
                _ => {}
            }
        }
        (device.is_keyboard() || device.is_mouse()).then_some(device)
    }

    fn add(&mut self, flags: u32, start: usize, purpose: u32, globals: Globals, locals: &Locals) {
        const CONSTANT: u32 = 1 << 0;
        const VARIABLE: u32 = 1 << 1;
        const RELATIVE: u32 = 1 << 2;
        if flags & CONSTANT != 0 {
            return;
        }
        let maximum = if globals.minimum >= 0 {
            i32::try_from(globals.large_maximum).unwrap_or(i32::MAX)
        } else {
            globals.maximum
        };
        for index in 0..globals.count {
            let nth = if flags & VARIABLE != 0 { index } else { 0 };
            let usage = locals.usage(nth as u32);
            let number = usage as u8;
            let kind = match (purpose, usage >> 16) {
                (KEYBOARD | KEYPAD, KEY_PAGE) if flags & VARIABLE != 0 => Kind::Key(number),
                (KEYBOARD | KEYPAD, KEY_PAGE) => Kind::Keys(number),
                (MOUSE | POINTER, BUTTON_PAGE)
                    if flags & VARIABLE != 0 && (1..=32).contains(&(usage & 0xFFFF)) =>
                {
                    Kind::Button(number - 1)
                }
                (MOUSE | POINTER, _) => match usage {
                    X => Kind::X,
                    Y => Kind::Y,
                    WHEEL => Kind::Wheel,
                    _ => continue,
                },
                _ => continue,
            };
            self.fields.push(Field {
                report: globals.report,
                offset: start + index * globals.size,
                bits: globals.size,
                minimum: globals.minimum,
                maximum,
                relative: flags & RELATIVE != 0,
                kind,
            });
        }
    }

    fn has(&self, wanted: impl Fn(Kind) -> bool) -> bool {
        self.fields.iter().any(|field| wanted(field.kind))
    }

    pub fn is_keyboard(&self) -> bool {
        self.has(|kind| matches!(kind, Kind::Key(_) | Kind::Keys(_)))
    }

    pub fn is_mouse(&self) -> bool {
        self.has(|kind| kind == Kind::X) && self.has(|kind| kind == Kind::Y)
    }

    /// Bytes of the longest report.
    pub fn longest(&self) -> usize {
        self.longest
    }

    pub fn report(&mut self, report: &[u8]) -> Vec<InputEvent> {
        let number = match report.first() {
            Some(&first) if self.numbered => first,
            _ => 0,
        };
        let mut events = Vec::new();
        let mut keys = None;
        let mut too_many_keys = false;
        let mut buttons = None;
        let (mut x, mut y, mut wheel) = (0i32, 0i32, 0i32);
        let mut position = self.position;
        for field in &self.fields {
            if field.report != number {
                continue;
            }
            let Some(value) = field.value(report) else {
                continue;
            };
            match field.kind {
                Kind::Key(key) => {
                    let keys = keys.get_or_insert_with(BTreeSet::new);
                    if value != 0 {
                        keys.insert(key);
                    }
                }
                Kind::Keys(first) => {
                    let keys = keys.get_or_insert_with(BTreeSet::new);
                    let key = value
                        .saturating_sub(field.minimum)
                        .saturating_add(first.into());
                    match key {
                        _ if !field.is_valid(value) => {}
                        1..=3 => too_many_keys = true,
                        4..=0xFF => {
                            keys.insert(key as u8);
                        }
                        _ => {}
                    }
                }
                Kind::Button(button) => {
                    let buttons = buttons.get_or_insert(0u32);
                    *buttons |= u32::from(value != 0) << button;
                }
                Kind::X if field.relative => x = x.saturating_add(value),
                Kind::Y if field.relative => y = y.saturating_add(value),
                Kind::X if field.is_valid(value) => position.0 = scaled(field, value),
                Kind::Y if field.is_valid(value) => position.1 = scaled(field, value),
                Kind::X | Kind::Y => {}
                Kind::Wheel => wheel = wheel.saturating_add(value),
            }
        }

        if position != self.position {
            self.position = position;
            let (x, y) = position;
            events.push(InputEvent::Position { x, y });
        }
        if (x, y) != (0, 0) {
            let step = |steps: i32| steps.clamp(-i32::from(i16::MAX), i16::MAX.into()) as i16;
            events.push(InputEvent::Move {
                x: step(x),
                y: step(y),
            });
        }
        if let Some(new) = buttons {
            let old = self.buttons.insert(number, new).unwrap_or(0);
            events.extend(button_changes(old, new));
        }
        if wheel != 0 {
            events.push(InputEvent::Wheel(wheel.clamp(-127, 127) as i8));
        }
        if let Some(new) = keys.filter(|_| !too_many_keys) {
            let old = self.keys.insert(number, new.clone()).unwrap_or_default();
            events.extend(key_changes(&old, &new));
        }
        events
    }

    /// Lets go of everything, because the device is gone.
    pub fn release(&mut self) -> Vec<InputEvent> {
        let mut events = Vec::new();
        for held in core::mem::take(&mut self.keys).values() {
            events.extend(key_changes(held, &BTreeSet::new()));
        }
        for held in core::mem::take(&mut self.buttons).values() {
            events.extend(button_changes(*held, 0));
        }
        events
    }
}

fn scaled(field: &Field, value: i32) -> u16 {
    let range = i64::from(field.maximum) - i64::from(field.minimum);
    let place = i64::from(value) - i64::from(field.minimum);
    (place * i64::from(POSITION_MAX) / range.max(1)) as u16
}

fn button_changes(old: u32, new: u32) -> impl Iterator<Item = InputEvent> {
    (0..32u8)
        .filter(move |button| (old ^ new) >> button & 1 != 0)
        .map(move |button| InputEvent::Button {
            button,
            pressed: new >> button & 1 != 0,
        })
}

/// Shift and its relatives go down first, so they count for the other keys.
fn key_changes(old: &BTreeSet<u8>, new: &BTreeSet<u8>) -> Vec<InputEvent> {
    let event = |usage: &u8, pressed| InputEvent::Key {
        usage: *usage,
        pressed,
    };
    let is_modifier = |usage: &&u8| **usage >= keys::LEFT_CONTROL;
    let (modifiers, others): (Vec<&u8>, Vec<&u8>) = new.difference(old).partition(is_modifier);
    let released = old.difference(new).map(|usage| event(usage, false));
    let pressed = modifiers.into_iter().chain(others);
    released
        .chain(pressed.map(|usage| event(usage, true)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYBOARD: &[u8] = &[
        0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00, 0x25,
        0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x95, 0x01, 0x75, 0x08, 0x81, 0x01, 0x95, 0x05,
        0x75, 0x01, 0x05, 0x08, 0x19, 0x01, 0x29, 0x05, 0x91, 0x02, 0x95, 0x01, 0x75, 0x03, 0x91,
        0x01, 0x95, 0x06, 0x75, 0x08, 0x15, 0x00, 0x25, 0xFF, 0x05, 0x07, 0x19, 0x00, 0x29, 0xFF,
        0x81, 0x00, 0xC0,
    ];

    /// As many wireless receivers have it: report 2 with movements of 12 bits.
    const RECEIVER: &[u8] = &[
        0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x85, 0x02, 0x09, 0x01, 0xA1, 0x00, 0x05, 0x09, 0x19,
        0x01, 0x29, 0x10, 0x15, 0x00, 0x25, 0x01, 0x95, 0x10, 0x75, 0x01, 0x81, 0x02, 0x05, 0x01,
        0x16, 0x01, 0xF8, 0x26, 0xFF, 0x07, 0x75, 0x0C, 0x95, 0x02, 0x09, 0x30, 0x09, 0x31, 0x81,
        0x06, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95, 0x01, 0x09, 0x38, 0x81, 0x06, 0x05, 0x0C,
        0x0A, 0x38, 0x02, 0x95, 0x01, 0x81, 0x06, 0xC0, 0xC0, 0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01,
        0x85, 0x03, 0x75, 0x10, 0x95, 0x02, 0x15, 0x01, 0x26, 0xFF, 0x02, 0x19, 0x01, 0x2A, 0xFF,
        0x02, 0x81, 0x00, 0xC0,
    ];

    const TABLET: &[u8] = &[
        0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x09, 0x01, 0xA1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29,
        0x03, 0x15, 0x00, 0x25, 0x01, 0x95, 0x03, 0x75, 0x01, 0x81, 0x02, 0x95, 0x01, 0x75, 0x05,
        0x81, 0x01, 0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x00, 0x26, 0xFF, 0x7F, 0x35, 0x00,
        0x46, 0xFF, 0x7F, 0x75, 0x10, 0x95, 0x02, 0x81, 0x02, 0x05, 0x01, 0x09, 0x38, 0x15, 0x81,
        0x25, 0x7F, 0x35, 0x00, 0x45, 0x00, 0x75, 0x08, 0x95, 0x01, 0x81, 0x06, 0xC0, 0xC0,
    ];

    fn key(usage: u8, pressed: bool) -> InputEvent {
        InputEvent::Key { usage, pressed }
    }

    #[test]
    fn a_keyboard_reports_changes() {
        let mut device = Device::new(KEYBOARD).unwrap();
        assert!(device.is_keyboard() && !device.is_mouse());
        assert_eq!(device.longest(), 8);
        assert_eq!(
            device.report(&[0x02, 0, 0x04, 0, 0, 0, 0, 0]),
            [key(0xE1, true), key(0x04, true)]
        );
        assert_eq!(
            device.report(&[0x00, 0, 0x05, 0x04, 0, 0, 0, 0]),
            [key(0xE1, false), key(0x05, true)]
        );
        assert_eq!(device.report(&[0x00, 0, 0x05, 0x04, 0, 0, 0, 0]), []);
        assert_eq!(device.release(), [key(0x04, false), key(0x05, false)]);
        assert_eq!(device.release(), []);
    }

    #[test]
    fn too_many_keys_change_nothing() {
        let mut device = Device::new(KEYBOARD).unwrap();
        device.report(&[0, 0, 0x04, 0, 0, 0, 0, 0]);
        assert_eq!(device.report(&[0, 0, 1, 1, 1, 1, 1, 1]), []);
        assert_eq!(device.report(&[0; 8]), [key(0x04, false)]);
    }

    #[test]
    fn impossible_keys_change_nothing() {
        // One key of 32 bits, numbered from 0xFF.
        let description = [
            0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07, 0x19, 0xFF, 0x29, 0xFF, 0x15, 0x00,
            0x27, 0xFF, 0xFF, 0xFF, 0x7F, 0x75, 0x20, 0x95, 0x01, 0x81, 0x00, 0xC0,
        ];
        let mut device = Device::new(&description).unwrap();
        assert_eq!(device.report(&[0xFF, 0xFF, 0xFF, 0x7F]), []);
    }

    #[test]
    fn a_keyboard_with_one_bit_for_each_key() {
        let description = [
            0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07, 0x19, 0x00, 0x29, 0xE7, 0x15, 0x00,
            0x25, 0x01, 0x75, 0x01, 0x95, 0xE8, 0x81, 0x02, 0xC0,
        ];
        let mut device = Device::new(&description).unwrap();
        assert_eq!(device.longest(), 29);
        let mut report = [0; 29];
        report[0x04 / 8] = 1 << 4;
        report[0xE1 / 8] = 1 << 1;
        assert_eq!(device.report(&report), [key(0xE1, true), key(0x04, true)]);
    }

    #[test]
    fn a_wireless_mouse_moves_clicks_and_scrolls() {
        let mut device = Device::new(RECEIVER).unwrap();
        assert!(device.is_mouse() && !device.is_keyboard());
        // Five to the left, three down, left button, wheel down.
        let report = [2, 1, 0, 0xFB, 0x3F, 0x00, 0xFF, 0];
        assert_eq!(
            device.report(&report),
            [
                InputEvent::Move { x: -5, y: 3 },
                InputEvent::Button {
                    button: 0,
                    pressed: true
                },
                InputEvent::Wheel(-1),
            ]
        );
        assert_eq!(device.report(&[3, 1, 0, 0xFB, 0x3F]), [], "a volume key");
        assert_eq!(
            device.release(),
            [InputEvent::Button {
                button: 0,
                pressed: false
            }]
        );
    }

    #[test]
    fn a_tablet_has_positions() {
        let mut device = Device::new(TABLET).unwrap();
        assert_eq!(
            device.report(&[0, 0xFF, 0x7F, 0x00, 0x40, 0]),
            [InputEvent::Position {
                x: POSITION_MAX,
                y: 0x4000
            }]
        );
        assert_eq!(device.report(&[0, 0xFF, 0x7F, 0x00, 0x40, 0]), []);
    }

    #[test]
    fn short_reports_are_no_problem() {
        let mut mouse = Device::new(RECEIVER).unwrap();
        for length in 0..8 {
            mouse.report(&[2, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF][..length.min(7)]);
        }
        let mut keyboard = Device::new(KEYBOARD).unwrap();
        assert_eq!(keyboard.report(&[]), []);
        assert_eq!(keyboard.report(&[1]), [key(0xE0, true)]);
    }

    #[test]
    fn other_devices_are_refused() {
        assert!(Device::new(&[]).is_none());
        let gamepad = [
            0x05, 0x01, 0x09, 0x05, 0xA1, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x00, 0x25, 0x7F,
            0x75, 0x08, 0x95, 0x02, 0x81, 0x02, 0xC0,
        ];
        assert!(Device::new(&gamepad).is_none());
    }

    #[test]
    fn a_short_description_cannot_use_much_memory() {
        let mut description = vec![
            0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07, 0x75, 0x01, 0x96, 0xF8, 0x07,
        ];
        for report in 1..=12 {
            description.extend([0x85, report, 0x19, 0x00, 0x29, 0xE7, 0x81, 0x02]);
        }
        description.push(0xC0);
        assert!(Device::new(&description).is_none());
    }

    #[test]
    fn broken_descriptions_never_panic() {
        for description in [KEYBOARD, RECEIVER, TABLET] {
            for length in 0..description.len() {
                Device::new(&description[..length]);
            }
            for place in 0..description.len() {
                for value in 0..=255 {
                    let mut broken = description.to_vec();
                    broken[place] = value;
                    if let Some(mut device) = Device::new(&broken) {
                        assert!(device.longest() <= MAX_REPORT);
                        device.report(&[0xFF; 64]);
                        device.report(&[0; 64]);
                        device.report(&[0x80; 5]);
                    }
                }
            }
        }
    }
}
