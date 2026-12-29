//! Starts drivers that are programs and break the rules. Only their own cell may
//! end, with a line that says where in the program it happened.

use alloc::vec;
use core::time::Duration;
use evolos_cell::{
    Handle,
    api::{Error, ExitReason, Rights, first},
    wait,
};
use evolos_protocol::{FromManager, Link, PciRange, Service, ToManager};

use crate::{FINE, start};

const FAILED: ExitReason = ExitReason::Exited(1);
/// The timer of the PC, a device whose registers are safe to read.
const TIMER: u64 = 0xFED0_0000;

type Manager = Link<FromManager, ToManager>;

pub struct Program {
    pub name: &'static str,
    grant: fn(&mut Manager) -> Result<(), Error>,
    text: &'static str,
    pub expected: ExitReason,
}

const fn fails(name: &'static str, text: &'static str) -> Program {
    Program {
        name,
        grant: nothing,
        text,
        expected: FAILED,
    }
}

pub const ALL: &[Program] = &[
    Program {
        name: "program-device",
        grant: registers_and_memory,
        text: r"
            function start() {
              const id = registers.read32(0);
              if (id >>> 16 !== 0x8086) throw `The timer says ${id}.`;
              const block = memory.take(8192);
              memory.write16(block + 8190, 0xBEEF);
              if (memory.read8(block + 8191) !== 0xBE) throw `The memory is wrong.`;
              return false;
            }
            function round() {}",
        expected: FINE,
    },
    Program {
        name: "program-foreign-register",
        grant: registers_and_memory,
        text: "function start() { registers.read32(4096); } function round() {}",
        expected: FAILED,
    },
    Program {
        name: "program-foreign-memory",
        grant: registers_and_memory,
        text: "function start() { memory.write32(0x200000, 1); } function round() {}",
        expected: FAILED,
    },
    Program {
        name: "program-restart",
        grant: ports,
        text: r#"function start() { ports.write("command", 0xFE); } function round() {}"#,
        expected: FAILED,
    },
    Program {
        name: "program-messages",
        grant: ports,
        text: "function start() {} function round() { while (true) input.move(1, 1); }",
        expected: FAILED,
    },
    fails(
        "program-no-right",
        r#"function start() { ports.read("data"); } function round() {}"#,
    ),
    fails(
        "program-endless",
        "function start() {} function round() { while (true); }",
    ),
    fails(
        "program-waits",
        "function start() {} function round() { while (true) time.wait(100); }",
    ),
    fails(
        "program-memory",
        "const all = []; function start() { while (true) all.push([1, 2, 3, 4]); } function round() {}",
    ),
    fails(
        "program-deep",
        "function start() { return start(); } function round() {}",
    ),
    fails("program-unreadable", "function start() { let 1; }"),
    Program {
        name: "program-busy",
        grant: nothing,
        text: r"
            function start() {}
            function round() { for (let count = 0; count < 20000; count++); }",
        expected: ExitReason::Killed,
    },
];

fn nothing(_: &mut Manager) -> Result<(), Error> {
    Ok(())
}

fn registers_and_memory(cell: &mut Manager) -> Result<(), Error> {
    let hardware = Handle::given(first::HARDWARE);
    let registers = hardware.device_memory(TIMER, 4096, false);
    let authority = Handle::given(first::DMA);
    let own = authority.duplicate(Rights::ALL);
    core::mem::forget((hardware, authority));
    let message = FromManager::LentDevice {
        vendor: 0,
        device: 0,
        range: PciRange {
            bytes: 4096,
            ..PciRange::default()
        },
        start: 0,
    };
    cell.give(&message, registers?, Rights::ALL)?;
    cell.give(&FromManager::Dma, own?, Rights::MANAGE)
}

fn ports(cell: &mut Manager) -> Result<(), Error> {
    let hardware = Handle::given(first::HARDWARE);
    let data = hardware.ports(0x60, 1);
    let command = hardware.ports(0x64, 1);
    core::mem::forget(hardware);
    cell.give(&FromManager::KeyboardData, data?, Rights::ALL)?;
    cell.give(&FromManager::KeyboardCommand, command?, Rights::ALL)
}

/// Runs the program. While it runs, `meanwhile` checks that others still can.
pub fn check(
    spawner: &Handle,
    interpreter: &Handle,
    program: &Program,
    meanwhile: impl Fn() -> bool,
) -> Result<Option<ExitReason>, Error> {
    let (cell, own) = start(spawner, interpreter, program.name)?;
    let mut link = Manager::new(own);
    (program.grant)(&mut link)?;
    let text = Handle::memory(program.text.len() as u64)?;
    let place = text.map(true)?;
    // SAFETY: New memory with room for the text. Nobody else has it yet.
    unsafe { place.copy_from_nonoverlapping(program.text.as_ptr(), program.text.len()) }
    let message = FromManager::Program {
        provides: vec![Service::Input],
    };
    link.give(&message, text, Rights::READ)?;

    let is_endless = program.expected == ExitReason::Killed;
    if is_endless {
        for _ in 0..20 {
            assert!(meanwhile(), "others have to go on");
        }
    }
    let time = Duration::from_secs(if is_endless { 1 } else { 60 });
    if wait(&[&cell], Some(time)).is_err() {
        cell.kill()?;
        wait(&[&cell], Some(Duration::from_secs(5)))?;
    }
    cell.ending()
}
