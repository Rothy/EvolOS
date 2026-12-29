//! The program for PS/2 has to do the same as the driver in Rust.

use super::*;
use alloc::collections::VecDeque;
use evolos_ps2::{Keyboard, Mouse};

const PROGRAM: &str = include_str!("../../../../drivers/input/ps2/program.js");
const RIGHTS: Rights = Rights {
    ports: true,
    registers: None,
    memory: false,
    input: true,
    usb: None,
    network: false,
};

/// A controller with a keyboard and a mouse.
struct Controller {
    time: Duration,
    log: Vec<String>,
    events: Vec<InputEvent>,
    /// Bytes for the PC and whether they come from the mouse.
    output: VecDeque<(u8, bool)>,
    settings: u8,
    /// Where the next byte goes.
    command: u8,
    busy_until: Duration,
    has_keyboard: bool,
    /// How many commands the keyboard misses before it answers.
    sleeps: usize,
    has_mouse: bool,
    has_wheel: bool,
    /// Commands that the devices got.
    keyboard: Vec<u8>,
    mouse: Vec<u8>,
}

impl Controller {
    fn new(has_keyboard: bool, has_mouse: bool, has_wheel: bool) -> Self {
        Controller {
            time: Duration::from_secs(7),
            log: Vec::new(),
            events: Vec::new(),
            output: VecDeque::from([(0x1C, false), (0x12, true)]),
            settings: 0b0011_0011,
            command: 0,
            busy_until: Duration::ZERO,
            has_keyboard,
            sleeps: 0,
            has_mouse,
            has_wheel,
            keyboard: Vec::new(),
            mouse: Vec::new(),
        }
    }

    fn keyboard_gets(&mut self, value: u8) {
        self.keyboard.push(value);
        if self.has_keyboard && self.keyboard.len() > self.sleeps {
            self.output.push_back((0xFA, false));
        }
    }

    fn mouse_gets(&mut self, value: u8) {
        self.mouse.push(value);
        if !self.has_mouse {
            return;
        }
        self.output.push_back((0xFA, true));
        if value == 0xF2 {
            let is_on = self
                .mouse
                .ends_with(&[0xF3, 200, 0xF3, 100, 0xF3, 80, 0xF2]);
            let id = if self.has_wheel && is_on { 3 } else { 0 };
            self.output.push_back((id, true));
        }
    }
}

impl Outside for Controller {
    fn now(&self) -> Duration {
        self.time
    }

    fn wait(&mut self, time: Duration) {
        self.time += time;
    }

    fn log(&mut self, text: &str) {
        self.log.push(text.into());
    }

    fn read_port(&mut self, port: Port) -> u8 {
        if port == Port::Data {
            return self.output.pop_front().map_or(0, |(byte, _)| byte);
        }
        let is_busy = u8::from(self.time < self.busy_until) << 1;
        let output = self.output.front();
        output.map_or(is_busy, |(_, is_mouse)| {
            is_busy | 1 | u8::from(*is_mouse) << 5
        })
    }

    fn write_port(&mut self, port: Port, value: u8) {
        assert!(self.time >= self.busy_until, "a byte got lost");
        self.busy_until = self.time + Duration::from_millis(3);
        if port == Port::Command {
            self.command = value;
            if value == 0x20 {
                self.output.push_back((self.settings, false));
            }
            return;
        }
        match core::mem::take(&mut self.command) {
            0x60 => self.settings = value,
            0xD4 => self.mouse_gets(value),
            _ => self.keyboard_gets(value),
        }
    }

    fn read(&mut self, _: Area, _: usize, _: u8) -> u32 {
        unreachable!()
    }

    fn write(&mut self, _: Area, _: usize, _: u8, _: u32) {
        unreachable!()
    }

    fn take(&mut self, _: usize) -> Option<u64> {
        unreachable!()
    }

    fn send(&mut self, event: InputEvent) {
        self.events.push(event);
    }

    fn ask(&mut self, _: UsbRequest) {}

    fn answer(&mut self, _: Duration) -> Result<Option<UsbEvent>, String> {
        Ok(None)
    }

    fn packets(&mut self, _: u8, _: &[u16], _: &mut dyn FnMut(Option<&[u8]>)) {}
}

fn started(controller: Controller) -> (Driver, Rc<RefCell<Controller>>, bool) {
    let controller = Rc::new(RefCell::new(controller));
    let mut driver = Driver::new(PROGRAM, RIGHTS, controller.clone()).unwrap();
    let found = driver.start().unwrap();
    (driver, controller, found)
}

#[test]
fn keyboard_and_mouse_are_prepared() {
    for (keyboard, mouse) in [(true, true), (true, false), (false, true)] {
        let (_, controller, found) = started(Controller::new(keyboard, mouse, true));
        let controller = controller.borrow();
        assert!(found && controller.output.is_empty());
        assert_eq!(
            controller.log,
            [format!("keyboard {keyboard}, mouse {mouse}")]
        );
        assert_eq!(controller.events, [InputEvent::Devices { keyboard, mouse }]);
        assert_eq!(controller.settings, 0b0111_0000);
        assert_eq!(controller.keyboard.last() == Some(&0xF4), keyboard);
        assert_eq!(controller.mouse.last() == Some(&0xF4), mouse);
    }
    let (_, controller, found) = started(Controller::new(false, false, false));
    assert!(!found && controller.borrow().events.is_empty());
}

#[test]
fn a_keyboard_may_be_slow_at_first() {
    let mut controller = Controller::new(true, false, false);
    controller.sleeps = 1;
    let (_, controller, found) = started(controller);
    assert!(found);
    assert_eq!(controller.borrow().keyboard, [0xF5, 0xF5, 0xF4]);
}

#[test]
fn the_events_are_those_of_the_driver_in_rust() {
    let mut random = 1_u32;
    let mut byte = || {
        random = random.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (random >> 16) as u8
    };
    for has_wheel in [true, false] {
        let (mut driver, controller, _) = started(Controller::new(true, true, has_wheel));
        controller.borrow_mut().events.clear();
        let mut keyboard = Keyboard::default();
        let mut mouse = Mouse::new(has_wheel);
        let mut expected = Vec::new();
        for (from_mouse, bytes) in [
            (true, &[0x00, 0x29, 5, 0xFE, 0xFF][..]),
            (true, &[0x08, 0, 0, 0x80]),
            (false, &[0xE1, 0x1D, 0x45, 0xE1, 0x9D, 0xC5, 0x1E, 0x9E]),
            (false, &[0xE0, 0x2A, 0xE0, 0x48, 0xE0, 0xC8, 0x48, 0x58]),
        ] {
            let bytes = bytes.iter().map(|&byte| (byte, from_mouse));
            controller.borrow_mut().output.extend(bytes);
        }
        for _ in 0..20_000 {
            let next = (byte(), byte() % 2 == 0);
            controller.borrow_mut().output.push_back(next);
        }
        for &(byte, from_mouse) in &controller.borrow().output {
            if from_mouse {
                expected.extend(mouse.byte(byte));
            } else {
                expected.extend(keyboard.byte(byte));
            }
        }
        while !controller.borrow().output.is_empty() {
            driver.round().unwrap();
        }
        assert!(expected.len() > 10_000);
        assert!(controller.borrow().events == expected);
    }
}
