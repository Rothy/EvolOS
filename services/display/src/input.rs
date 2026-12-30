//! Combines all keyboards and mice into one stream for the window.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{InputEvent, Key, POSITION_MAX, WindowEvent, keys};

const REPEAT_DELAY: Duration = Duration::from_millis(450);
const REPEAT_TIME: Duration = Duration::from_millis(33);
/// Faster movements than this many steps at once go further.
const FAST: i32 = 6;

#[derive(Default)]
struct Source {
    keys: BTreeSet<u8>,
    buttons: u8,
    keyboard: bool,
    mouse: bool,
}

/// What a driver is called here. Its keys go up when it ends.
pub type SourceId = u32;

#[derive(Default)]
pub struct Input {
    width: u32,
    height: u32,
    sources: BTreeMap<SourceId, Source>,
    caps_lock: bool,
    /// A key for the menu that is down, as long as nothing else happened since.
    alone: Option<u8>,
    repeat: Option<(SourceId, u8, Duration)>,
    x: u32,
    y: u32,
    /// The buttons that are down now were not meant for the window.
    is_taken: bool,
}

impl Input {
    pub fn new(width: u32, height: u32) -> Self {
        Input {
            width,
            height,
            x: width / 2,
            y: height / 2,
            ..Input::default()
        }
    }

    /// Place of the pointer, or `None` while there is no mouse.
    pub fn pointer(&self) -> Option<(u32, u32)> {
        self.has_mouse().then_some((self.x, self.y))
    }

    fn has_mouse(&self) -> bool {
        self.sources.values().any(|source| source.mouse)
    }

    pub fn devices(&self) -> WindowEvent {
        WindowEvent::Devices {
            keyboard: self.sources.values().any(|source| source.keyboard),
            mouse: self.has_mouse(),
        }
    }

    pub fn pointer_event(&self) -> WindowEvent {
        WindowEvent::Pointer {
            x: self.x,
            y: self.y,
            pressed: self.is_pressed(),
        }
    }

    /// Whether the window sees a button that is down.
    pub fn is_pressed(&self) -> bool {
        !self.is_taken && self.is_button_down()
    }

    fn is_button_down(&self) -> bool {
        self.sources.values().any(|source| source.buttons & 1 != 0)
    }

    /// What is held now has done its work. The window never sees the button, and no
    /// key repeats. Both count again as soon as somebody presses them anew.
    pub fn take_held(&mut self) {
        self.is_taken = self.is_button_down();
        self.repeat = None;
        self.alone = None;
    }

    fn free_released(&mut self) {
        self.is_taken &= self.is_button_down();
    }

    /// Movements and devices are not returned, because only the last state counts.
    pub fn event(&mut self, id: SourceId, event: InputEvent, now: Duration) -> Vec<WindowEvent> {
        let mut events = Vec::new();
        let is_first = !self.sources.values().any(|source| !source.keys.is_empty());
        let source = self.sources.entry(id).or_default();
        match event {
            InputEvent::Devices { keyboard, mouse } => {
                source.keyboard = keyboard;
                source.mouse = mouse;
                if !keyboard {
                    source.keys.clear();
                    self.alone = None;
                    self.repeat = self.repeat.filter(|&(repeating, ..)| repeating != id);
                }
                if !mouse {
                    source.buttons = 0;
                    self.free_released();
                }
            }
            InputEvent::Key { usage, pressed } => {
                if !pressed {
                    source.keys.remove(&usage);
                    if self
                        .repeat
                        .is_some_and(|(_, repeated, _)| repeated == usage)
                    {
                        self.repeat = None;
                    }
                    if self.alone.take_if(|alone| *alone == usage).is_some() {
                        events.push(self.key(keys::MENU));
                    }
                } else if source.keys.insert(usage) {
                    // A combination such as Command + C is no order for the menu.
                    self.alone = Some(usage).filter(|&usage| is_first && is_for_menu(usage));
                    if is_modifier(usage) {
                        return events;
                    }
                    if usage == keys::CAPS_LOCK {
                        self.caps_lock = !self.caps_lock;
                    } else {
                        let due = now + REPEAT_DELAY;
                        self.repeat = (!happens_once(usage)).then_some((id, usage, due));
                        events.push(self.key(usage));
                    }
                }
            }
            InputEvent::Move { x, y } => {
                source.mouse = true;
                self.x = moved(self.x, x, self.width);
                self.y = moved(self.y, y, self.height);
            }
            InputEvent::Position { x, y } => {
                source.mouse = true;
                let place = |value: u16, size: u32| {
                    u32::from(value.min(POSITION_MAX)) * (size - 1) / u32::from(POSITION_MAX)
                };
                self.x = place(x, self.width);
                self.y = place(y, self.height);
            }
            InputEvent::Button { button, pressed } => {
                self.alone = None;
                let bit = 1u8.checked_shl(button.into()).unwrap_or(0);
                if pressed {
                    source.buttons |= bit;
                } else {
                    source.buttons &= !bit;
                    self.free_released();
                }
                events.push(self.pointer_event());
            }
            InputEvent::Wheel(steps) => {
                self.alone = None;
                events.push(WindowEvent::Wheel(steps.into()));
            }
        }
        events
    }

    /// The driver has ended, so it can no longer report released keys.
    pub fn remove(&mut self, id: SourceId) {
        self.sources.remove(&id);
        self.alone = None;
        if self.repeat.is_some_and(|(source, ..)| source == id) {
            self.repeat = None;
        }
        self.free_released();
    }

    /// Returns the key that repeats at this time.
    pub fn repeat(&mut self, now: Duration) -> Option<WindowEvent> {
        let (id, usage, due) = self.repeat?;
        if now < due {
            return None;
        }
        self.repeat = Some((id, usage, now + REPEAT_TIME));
        Some(self.key(usage))
    }

    pub fn next_repeat(&self) -> Option<Duration> {
        self.repeat.map(|(_, _, due)| due)
    }

    fn key(&self, usage: u8) -> WindowEvent {
        let held = |usage: u8| {
            self.sources
                .values()
                .any(|source| source.keys.contains(&usage))
        };
        WindowEvent::Key(Key {
            usage,
            shift: held(keys::LEFT_SHIFT) || held(keys::RIGHT_SHIFT),
            control: held(keys::LEFT_CONTROL) || held(keys::RIGHT_CONTROL),
            alt: held(keys::LEFT_ALT),
            alt_graph: held(keys::RIGHT_ALT),
            caps_lock: self.caps_lock,
        })
    }
}

fn is_for_menu(usage: u8) -> bool {
    matches!(usage, keys::LEFT_COMMAND | keys::RIGHT_COMMAND)
}

fn is_modifier(usage: u8) -> bool {
    usage >= keys::LEFT_CONTROL
}

/// These keys agree, decline and switch. Held too long, they would answer a card
/// that has just opened, or switch a lamp on and off.
fn happens_once(usage: u8) -> bool {
    matches!(usage, keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE)
}

fn moved(place: u32, steps: i16, size: u32) -> u32 {
    let steps = i32::from(steps);
    let fast = (steps.abs() - FAST).max(0) * steps.signum();
    (place as i32 + steps + fast).clamp(0, size as i32 - 1) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Duration = Duration::from_secs(1);

    fn press(input: &mut Input, id: SourceId, usage: u8) -> Vec<WindowEvent> {
        let pressed = InputEvent::Key {
            usage,
            pressed: true,
        };
        input.event(id, pressed, NOW)
    }

    fn key(event: &WindowEvent) -> Key {
        match event {
            WindowEvent::Key(key) => *key,
            _ => panic!("{event:?} is no key"),
        }
    }

    fn let_go(input: &mut Input, id: SourceId, usage: u8) -> Vec<WindowEvent> {
        let released = InputEvent::Key {
            usage,
            pressed: false,
        };
        input.event(id, released, NOW)
    }

    /// Says nothing to the window, except for a key of the menu.
    fn release(input: &mut Input, id: SourceId, usage: u8) {
        assert_eq!(let_go(input, id, usage), []);
    }

    #[test]
    fn a_key_for_the_menu_counts_when_it_goes_up_alone() {
        let mut input = Input::new(100, 100);
        for usage in [keys::LEFT_COMMAND, keys::RIGHT_COMMAND] {
            assert!(press(&mut input, 1, usage).is_empty());
            // A PS/2 keyboard says again and again that a key is down.
            assert!(press(&mut input, 1, usage).is_empty());
            assert_eq!(input.next_repeat(), None);
            let events = let_go(&mut input, 1, usage);
            assert_eq!(events.len(), 1);
            assert_eq!(key(&events[0]).usage, keys::MENU);
            assert!(let_go(&mut input, 1, usage).is_empty());
        }
    }

    #[test]
    fn a_combination_does_not_open_the_menu() {
        let mut input = Input::new(100, 100);
        let c = keys::A + 2;
        for (first, second) in [
            (keys::LEFT_COMMAND, c),
            (c, keys::LEFT_COMMAND),
            (keys::RIGHT_COMMAND, keys::LEFT_SHIFT),
            (keys::LEFT_COMMAND, keys::RIGHT_COMMAND),
        ] {
            // They can be on two keyboards.
            press(&mut input, 1, first);
            press(&mut input, 2, second);
            assert!(let_go(&mut input, 2, second).is_empty());
            assert!(let_go(&mut input, 1, first).is_empty());
        }
        let click = |pressed| InputEvent::Button { button: 0, pressed };
        for event in [click(true), click(false), InputEvent::Wheel(1)] {
            press(&mut input, 1, keys::LEFT_COMMAND);
            input.event(2, event, NOW);
            assert!(let_go(&mut input, 1, keys::LEFT_COMMAND).is_empty());
        }
        press(&mut input, 1, keys::LEFT_COMMAND);
        input.remove(1);
        assert!(let_go(&mut input, 1, keys::LEFT_COMMAND).is_empty());
    }

    #[test]
    fn modifiers_work_across_keyboards() {
        let mut input = Input::new(100, 100);
        assert_eq!(press(&mut input, 1, keys::LEFT_SHIFT), []);
        let events = press(&mut input, 2, keys::A);
        assert!(key(&events[0]).shift && !key(&events[0]).control);
        release(&mut input, 1, keys::LEFT_SHIFT);
        assert!(!key(&press(&mut input, 1, keys::Z)[0]).shift);
    }

    #[test]
    fn caps_lock_stays_on_until_the_next_press() {
        let mut input = Input::new(100, 100);
        press(&mut input, 1, keys::CAPS_LOCK);
        release(&mut input, 1, keys::CAPS_LOCK);
        assert!(key(&press(&mut input, 1, keys::A)[0]).caps_lock);
        press(&mut input, 1, keys::CAPS_LOCK);
        assert!(!key(&press(&mut input, 1, keys::Z)[0]).caps_lock);
    }

    #[test]
    fn a_held_key_repeats_until_it_is_released() {
        let mut input = Input::new(100, 100);
        press(&mut input, 1, keys::A);
        assert_eq!(
            press(&mut input, 1, keys::A),
            [],
            "sent by the keyboard itself"
        );
        assert_eq!(input.repeat(NOW), None);
        let later = input.next_repeat().unwrap();
        assert!(input.repeat(later).is_some());
        assert_eq!(input.repeat(later), None);
        release(&mut input, 1, keys::A);
        assert_eq!(input.next_repeat(), None);
    }

    #[test]
    fn a_held_key_that_decides_something_happens_once() {
        let mut input = Input::new(100, 100);
        for usage in [keys::ENTER, keys::KEYPAD_ENTER, keys::SPACE] {
            press(&mut input, 1, keys::A);
            assert_eq!(key(&press(&mut input, 1, usage)[0]).usage, usage);
            assert_eq!(input.next_repeat(), None, "the letter ends too");
            assert_eq!(input.repeat(NOW + Duration::from_secs(9)), None);
            assert_eq!(press(&mut input, 1, usage), []);
            release(&mut input, 1, usage);
            assert_eq!(press(&mut input, 1, usage).len(), 1, "pressed again");
            release(&mut input, 1, usage);
            release(&mut input, 1, keys::A);
        }
    }

    #[test]
    fn a_held_key_ends_with_its_keyboard() {
        let mut input = Input::new(100, 100);
        press(&mut input, 1, keys::A);
        let gone = InputEvent::Devices {
            keyboard: false,
            mouse: true,
        };
        input.event(2, gone, NOW);
        assert!(input.next_repeat().is_some(), "another keyboard");
        input.event(1, gone, NOW);
        assert_eq!(input.next_repeat(), None);
    }

    #[test]
    fn keys_of_a_crashed_driver_go_up() {
        let mut input = Input::new(100, 100);
        let there = InputEvent::Devices {
            keyboard: true,
            mouse: true,
        };
        input.event(1, there, NOW);
        press(&mut input, 1, keys::LEFT_SHIFT);
        press(&mut input, 1, keys::A);
        let button = InputEvent::Button {
            button: 0,
            pressed: true,
        };
        input.event(1, button, NOW);
        assert!(input.pointer().is_some());
        input.remove(1);
        assert_eq!(
            input.devices(),
            WindowEvent::Devices {
                keyboard: false,
                mouse: false
            }
        );
        assert!(matches!(
            input.pointer_event(),
            WindowEvent::Pointer { pressed: false, .. }
        ));
        assert_eq!((input.pointer(), input.next_repeat()), (None, None));
        assert!(!key(&press(&mut input, 2, keys::A)[0]).shift);
    }

    #[test]
    fn a_button_that_was_taken_counts_again_after_it_was_up() {
        let mut input = Input::new(100, 100);
        let mut button = |id, pressed| {
            let button = InputEvent::Button { button: 0, pressed };
            input.event(id, button, NOW);
            if id == 1 && pressed {
                input.take_held();
            }
            input.is_pressed()
        };
        assert!(!button(1, true));
        assert!(!button(2, true), "another mouse during that");
        assert!(!button(1, false));
        assert!(!button(2, false));
        assert!(button(2, true));
        assert!(!button(2, false));
        assert!(!button(1, true));
        input.remove(1);
        let pressed = InputEvent::Button {
            button: 0,
            pressed: true,
        };
        input.event(3, pressed, NOW);
        assert!(input.is_pressed(), "the first mouse is gone");
    }

    #[test]
    fn the_pointer_stays_on_the_screen() {
        let mut input = Input::new(800, 600);
        for (x, y) in [(i16::MIN, i16::MIN), (i16::MAX, i16::MAX)] {
            input.event(1, InputEvent::Move { x, y }, NOW);
        }
        assert_eq!(input.pointer(), Some((799, 599)));
        for (x, y, place) in [(0, 0, (0, 0)), (POSITION_MAX, u16::MAX, (799, 599))] {
            input.event(1, InputEvent::Position { x, y }, NOW);
            assert_eq!(input.pointer(), Some(place));
        }
    }
}
