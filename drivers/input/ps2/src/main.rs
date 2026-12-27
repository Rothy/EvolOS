//! Driver for keyboards and mice at the old PS/2 controller.
#![no_std]
#![no_main]

use core::time::Duration;
use evolos_cell::{Handle, log, now, sleep, wait};
use evolos_protocol::{FromManager, InputDriver};
use evolos_ps2::{Keyboard, Mouse};

evolos_cell::main!(main, heap: 256 << 10);

const OUTPUT_FULL: u8 = 1 << 0;
const INPUT_FULL: u8 = 1 << 1;
const FROM_MOUSE: u8 = 1 << 5;
const ACKNOWLEDGED: u8 = 0xFA;
const POLL: Duration = Duration::from_millis(5);
/// More than keyboard and mouse can send between two rounds.
const BYTES_PER_ROUND: usize = 64;

struct Controller {
    data: Handle,
    command: Handle,
}

impl Controller {
    fn status(&self) -> u8 {
        self.command.port_read(0, 1).unwrap_or(0xFF) as u8
    }

    /// The next byte and whether it comes from the mouse.
    fn read(&self) -> Option<(u8, bool)> {
        let status = self.status();
        if status == 0xFF || status & OUTPUT_FULL == 0 {
            return None;
        }
        let byte = self.data.port_read(0, 1).ok()? as u8;
        Some((byte, status & FROM_MOUSE != 0))
    }

    fn write(&self, port: &Handle, value: u8) {
        let end = now() + Duration::from_millis(100);
        while self.status() & INPUT_FULL != 0 && now() < end {
            sleep(Duration::from_millis(1));
        }
        let _ = port.port_write(0, 1, value.into());
    }

    fn answer(&self, time: Duration) -> Option<u8> {
        let end = now() + time;
        loop {
            // The computer can stand still for longer than `time`, so there is
            // always a look after it.
            let is_last = now() >= end;
            if let Some((byte, _)) = self.read() {
                return Some(byte);
            }
            if is_last {
                return None;
            }
            sleep(Duration::from_millis(1));
        }
    }

    /// Throws away what is left in the controller.
    fn drain(&self) {
        for _ in 0..64 {
            if self.read().is_none() {
                return;
            }
        }
    }

    fn keyboard(&self, value: u8) -> bool {
        self.write(&self.data, value);
        self.acknowledged()
    }

    fn mouse(&self, value: u8) -> bool {
        const TO_MOUSE: u8 = 0xD4;
        self.write(&self.command, TO_MOUSE);
        self.write(&self.data, value);
        self.acknowledged()
    }

    fn acknowledged(&self) -> bool {
        (0..8)
            .map_while(|_| self.answer(Duration::from_millis(50)))
            .any(|byte| byte == ACKNOWLEDGED)
    }

    /// Returns whether there is a keyboard, and the mouse.
    fn prepare(&self) -> (bool, Option<Mouse>) {
        const KEYBOARD_OFF: u8 = 0xAD;
        const KEYBOARD_ON: u8 = 0xAE;
        const MOUSE_OFF: u8 = 0xA7;
        const MOUSE_ON: u8 = 0xA8;
        const READ_SETTINGS: u8 = 0x20;
        const WRITE_SETTINGS: u8 = 0x60;
        const INTERRUPTS: u8 = 0b11;
        const TRANSLATE: u8 = 1 << 6;
        const DEFAULTS: u8 = 0xF6;
        const SEND: u8 = 0xF4;
        const STOP: u8 = 0xF5;
        const SAMPLE_RATE: u8 = 0xF3;
        const IDENTIFY: u8 = 0xF2;

        if self.status() == 0xFF {
            return (false, None);
        }
        self.write(&self.command, KEYBOARD_OFF);
        self.write(&self.command, MOUSE_OFF);
        self.drain();
        self.write(&self.command, READ_SETTINGS);
        let Some(settings) = self.answer(Duration::from_millis(100)) else {
            return (false, None);
        };
        self.write(&self.command, WRITE_SETTINGS);
        self.write(&self.data, settings & !INTERRUPTS | TRANSLATE);

        self.write(&self.command, MOUSE_ON);
        let mouse = self.mouse(DEFAULTS).then(|| {
            // This sequence switches the wheel on.
            for rate in [200, 100, 80] {
                self.mouse(SAMPLE_RATE);
                self.mouse(rate);
            }
            self.mouse(IDENTIFY);
            Mouse::new(self.answer(Duration::from_millis(50)) == Some(3))
        });
        self.write(&self.command, KEYBOARD_ON);
        // Some need a while after a start before they answer.
        let keyboard = self.keyboard(STOP) || self.keyboard(STOP);
        self.drain();
        if keyboard {
            self.keyboard(SEND);
        }
        if mouse.is_some() {
            self.mouse(SEND);
        }
        (keyboard, mouse)
    }
}

fn main() {
    let mut driver = InputDriver::default();
    let mut data = None;
    let controller = loop {
        match driver.next_grant() {
            Some((FromManager::KeyboardData, port)) => data = port,
            Some((FromManager::KeyboardCommand, Some(command))) => {
                if let Some(data) = data.take() {
                    break Controller { data, command };
                }
            }
            Some(_) => {}
            None => {
                let _ = wait(&[driver.handle()], None);
            }
        }
    };
    let (has_keyboard, mut mouse) = controller.prepare();
    log!("keyboard {has_keyboard}, mouse {}", mouse.is_some());
    if !has_keyboard && mouse.is_none() {
        return;
    }
    driver.set_devices(has_keyboard, mouse.is_some());
    let mut keyboard = Keyboard::default();
    loop {
        while driver.next_grant().is_some() {}
        for _ in 0..BYTES_PER_ROUND {
            let Some((byte, from_mouse)) = controller.read() else {
                break;
            };
            if !from_mouse {
                if let Some(event) = keyboard.byte(byte) {
                    driver.send(event);
                }
            } else if let Some(mouse) = &mut mouse {
                mouse
                    .byte(byte)
                    .into_iter()
                    .for_each(|event| driver.send(event));
            }
        }
        driver.flush();
        sleep(POLL);
    }
}
