use super::*;
use alloc::{collections::VecDeque, format, vec};
use evolos_protocol::LOST;

mod camera;
mod network;
mod ps2;
mod usb;

const ALL: Rights = Rights {
    ports: true,
    registers: Some(4096),
    memory: true,
    input: true,
    usb: Some(Vec::new()),
    network: true,
};

/// Remembers what a program did.
#[derive(Default)]
struct Fake {
    time: Duration,
    log: Vec<String>,
    ports: Vec<(Port, u8)>,
    registers: Vec<(usize, u8, u32)>,
    blocks: Vec<Vec<u8>>,
    events: Vec<InputEvent>,
    asked: Vec<UsbRequest>,
    answers: VecDeque<UsbEvent>,
    /// What the packets of a stream hold.
    stream: VecDeque<Vec<u8>>,
    is_gone: bool,
}

impl Outside for Fake {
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
        match port {
            Port::Data => 0x1E,
            Port::Command => 0x14,
        }
    }

    fn write_port(&mut self, port: Port, value: u8) {
        self.ports.push((port, value));
    }

    fn read(&mut self, area: Area, offset: usize, bytes: u8) -> u32 {
        match area {
            Area::Registers => 0xF000_0000 + offset as u32,
            Area::Memory(block) => {
                let bytes = self.blocks[block][offset..][..bytes.into()].iter();
                bytes.rev().fold(0, |all, &byte| all << 8 | u32::from(byte))
            }
        }
    }

    fn write(&mut self, area: Area, offset: usize, bytes: u8, value: u32) {
        match area {
            Area::Registers => self.registers.push((offset, bytes, value)),
            Area::Memory(block) => self.blocks[block][offset..][..bytes.into()]
                .copy_from_slice(&value.to_le_bytes()[..bytes.into()]),
        }
    }

    fn take(&mut self, pages: usize) -> Option<u64> {
        self.blocks.push(vec![0; pages * PAGE]);
        Some(0x1_0000_0000 + self.blocks.len() as u64 * 0x100_0000)
    }

    fn send(&mut self, event: InputEvent) {
        self.events.push(event);
    }

    fn ask(&mut self, request: UsbRequest) {
        self.asked.push(request);
    }

    fn answer(&mut self, time: Duration) -> Result<Option<UsbEvent>, String> {
        if self.is_gone {
            return Err("The device is gone.".into());
        }
        let answer = self.answers.pop_front();
        if answer.is_none() {
            self.time += time;
        }
        Ok(answer)
    }

    fn packets(&mut self, _: u8, lengths: &[u16], each: &mut dyn FnMut(Option<&[u8]>)) {
        for &length in lengths {
            let packet = (length != LOST).then(|| self.stream.pop_front().unwrap());
            each(packet.as_deref());
        }
    }
}

fn read(source: &str, rights: Rights) -> (Result<Driver, String>, Rc<RefCell<Fake>>) {
    let fake = Rc::new(RefCell::new(Fake::default()));
    (Driver::new(source, rights, fake.clone()), fake)
}

fn start(body: &str, rights: Rights) -> (Result<bool, String>, Rc<RefCell<Fake>>) {
    let source = format!("function start() {{\n{body}\n}}\nfunction round() {{}}");
    let (driver, fake) = read(&source, rights);
    (driver.and_then(|mut driver| driver.start()), fake)
}

fn problem(body: &str) -> String {
    start(body, ALL).0.unwrap_err()
}

fn refusal(source: &str) -> String {
    read(source, ALL).0.err().unwrap()
}

#[test]
fn a_program_reaches_its_device() {
    let (result, fake) = start(
        "ports.write('data', ports.read('command') | 1);
        registers.write32(8, registers.read32(4) | 1);
        registers.write8(3, 255);
        const place = memory.take(5000);
        memory.write16(place + 4098, 0xABCD);
        log.write(memory.read32(place + 4096));
        log.write(memory.read8(place + 4099));",
        ALL,
    );
    assert_eq!(result, Ok(true));
    let fake = fake.borrow();
    assert_eq!(fake.ports, [(Port::Data, 0x15)]);
    assert_eq!(fake.registers, [(8, 4, 0xF000_0005), (3, 1, 255)]);
    assert_eq!(fake.blocks[0].len(), 2 * PAGE);
    assert_eq!(fake.log, ["2882338816", "171"]);
}

#[test]
fn events_reach_the_service() {
    let (result, fake) = start(
        "input.devices(true, false); input.key(4, true); input.move(-3, 256);
        input.position(0, 32767); input.button(2, false); input.wheel(-1);",
        ALL,
    );
    assert_eq!(result, Ok(true));
    let expected = [
        InputEvent::Devices {
            keyboard: true,
            mouse: false,
        },
        InputEvent::Key {
            usage: 4,
            pressed: true,
        },
        InputEvent::Move { x: -3, y: 256 },
        InputEvent::Position { x: 0, y: 32767 },
        InputEvent::Button {
            button: 2,
            pressed: false,
        },
        InputEvent::Wheel(-1),
    ];
    assert_eq!(fake.borrow().events, expected);
}

#[test]
fn a_right_that_is_missing_is_refused_before_the_start() {
    let none = Rights::default();
    for (ability, call) in [
        ("ports", "ports.read('data')"),
        ("registers", "registers.read32(0)"),
        ("memory", "memory.take(1)"),
        ("input", "input.wheel(1)"),
        ("usb", "usb.read(0x81, 8, 0)"),
        ("camera", "camera.modes([])"),
        ("network", "network.next(0)"),
    ] {
        let (result, fake) = start(&format!("log.write('a');\n{call};"), none.clone());
        let expected = format!("start, line 1: This driver has no right to use {ability}.");
        assert_eq!(result.unwrap_err(), expected);
        assert!(fake.borrow().log.is_empty());
    }
    let text = problem("fetch('https://example.org');");
    assert!(text.starts_with("start, line 1: "), "{text}");
    let text = problem("nothing();");
    let expected = "start, line 1: nothing is not known. This driver can use time, log, ports, ";
    assert!(text.starts_with(expected), "{text}");
}

#[test]
fn nothing_outside_of_the_device_can_be_reached() {
    for (call, reason) in [
        ("ports.read('disk')", "\"data\" or \"command\""),
        ("ports.read(0x1F0)", "\"data\" or \"command\""),
        ("ports.write('data', 256)", "from 0 to 255"),
        ("registers.read32(4096)", "from 0 to 4092"),
        ("registers.read32(-4)", "from 0 to 4092"),
        ("registers.read32(2)", "multiple of 4"),
        ("registers.read8(0.5)", "whole number"),
        ("registers.read8('0')", "whole number"),
        ("registers.read8(NaN)", "whole number"),
        ("registers.read8()", "whole number"),
        ("registers.write8(0)", "whole number"),
        ("registers.write16(0, 65536)", "from 0 to 65535"),
        ("registers.write32(0, 2 ** 32)", "from -2147483648"),
        ("registers.reset()", "registers.reset"),
        ("memory.read8(0)", "not in memory"),
        ("memory.read8(memory.take(1) - 1)", "not in memory"),
        ("memory.read8(memory.take(1) + 4096)", "not in memory"),
        ("memory.read32(memory.take(1) + 4090)", "multiple of 4"),
        ("memory.take(0)", "from 1 to"),
        ("input.key(256, true)", "from 0 to 255"),
        ("input.key(4, 1)", "true or false"),
        ("input.position(0, 32768)", "from 0 to 32767"),
    ] {
        let (result, fake) = start(&format!("{call};"), ALL);
        let text = result.unwrap_err();
        assert!(
            text.starts_with("start, line 2: ") && text.contains(reason),
            "{call}: {text}"
        );
        let fake = fake.borrow();
        assert!(fake.ports.is_empty() && fake.registers.is_empty() && fake.events.is_empty());
    }
}

#[test]
fn a_program_cannot_catch_that_it_was_refused() {
    let text = problem("try { registers.read8(4096); } catch { }\nregisters.write8(0, 1);");
    assert!(text.starts_with("start, line 2: "), "{text}");
}

#[test]
fn commands_that_reach_more_than_keyboard_and_mouse_are_locked() {
    let is_allowed = |command: &u8| {
        let (result, fake) = start(&format!("ports.write('command', {command});"), ALL);
        let is_written = fake.borrow().ports == [(Port::Command, *command)];
        assert_eq!(result.is_ok(), is_written);
        if let Err(text) = result {
            assert!(text.contains("locked"), "{text}");
        }
        is_written
    };
    let allowed: Vec<u8> = (0..=255).filter(is_allowed).collect();
    let expected = [0x20, 0x60, 0xA7, 0xA8, 0xA9, 0xAA, 0xAB, 0xAD, 0xAE, 0xD4];
    assert_eq!(allowed, expected);
}

#[test]
fn an_endless_program_is_stopped() {
    let text = problem("let n = 0;\nwhile (true) n++;");
    assert!(
        text.starts_with("start, line 3: This takes too long"),
        "{text}"
    );
    for body in ["while (true) time.wait(1);", "time.wait(10001);"] {
        let text = problem(body);
        assert!(text.contains("longer than 10 seconds"), "{text}");
    }

    let source = "function start() {}\nfunction round() {\n  while (true) time.wait(1);\n}";
    let (driver, fake) = read(source, ALL);
    let mut driver = driver.unwrap();
    driver.start().unwrap();
    let text = driver.round().unwrap_err();
    assert!(text.starts_with("round, line 3: "), "{text}");
    assert!(text.contains("longer than 1 second"), "{text}");
    assert!(fake.borrow().time <= Duration::from_secs(1));
}

#[test]
fn each_round_has_its_own_limits_and_is_followed_by_a_rest() {
    let source = "let n = 0;
        function start() { n = 3; }
        function round() {
            for (let i = 0; i < 100; i++) input.wheel(1);
            time.wait(n);
            n *= 4;
        }";
    let (driver, fake) = read(source, ALL);
    let mut driver = driver.unwrap();
    assert_eq!(driver.start(), Ok(true));
    let rests: Vec<u128> = (0..4)
        .map(|_| driver.round().unwrap().as_millis())
        .collect();
    assert_eq!(rests, [5, 12, 48, 192]);
    assert_eq!(fake.borrow().events.len(), 400);
}

#[test]
fn memory_messages_and_lines_are_limited() {
    let text = problem("const all = [];\nwhile (true) all.push('abc'.repeat(1000));");
    assert!(text.contains("too much memory"), "{text}");
    let text = problem("while (true) memory.take(4096);");
    assert!(text.contains("1 MiB"), "{text}");
    let text = problem("while (true) input.wheel(1);");
    assert!(text.contains("128 messages"), "{text}");
    let (result, fake) = start("for (let i = 0; i < 1000; i++) log.write('a\\nb');", ALL);
    assert_eq!(result, Ok(true));
    let log = &fake.borrow().log;
    assert_eq!(log.len(), 101);
    assert_eq!(log[0], "a b");
    assert!(log[100].contains("left out"));
}

#[test]
fn a_faulty_program_names_the_place() {
    assert_eq!(
        problem("const list = null;\nlist.push(1);"),
        "start, line 3: Cannot call push of list, which is null."
    );
    let text = refusal("function start() {\n  class A {}\n}");
    assert!(text.starts_with("line 2, column 3: "), "{text}");
    assert_eq!(
        refusal("function start() {}"),
        "The program has no function round."
    );
    assert_eq!(
        refusal("const start = 1; function round() {}"),
        "The program has no function start."
    );
    let text = refusal(&"// a\n".repeat(LONGEST_PROGRAM / 5 + 1));
    assert!(text.contains("64 KiB"), "{text}");
}

#[test]
fn a_program_can_say_that_there_is_no_device() {
    assert_eq!(start("return false;", ALL).0, Ok(false));
    assert_eq!(start("return;", ALL).0, Ok(true));
    let (driver, _) = read("function start() {}\r\nfunction round() {}\r\n", ALL);
    assert_eq!(driver.unwrap().start(), Ok(true));
}
