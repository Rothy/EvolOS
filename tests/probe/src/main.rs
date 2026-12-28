//! Runs as the first cell of a test image. It starts copies of itself that
//! misbehave in every way known so far, and checks that only they suffer.
#![no_std]
#![no_main]

extern crate alloc;

mod devices;
mod programs;

use alloc::{boxed::Box, format, sync::Arc, vec, vec::Vec};
use core::{
    arch::asm,
    hint::black_box,
    sync::atomic::{AtomicU32, AtomicU64, Ordering},
    time::Duration,
};
use evolos_cell::{
    Handle, Spawn,
    api::{Call, Error, ExitReason, PowerAction, Priority, Rights, first},
    exit, log, now, raw_call, spawn_thread,
    sync::{futex_wait, futex_wake},
    wait,
};

evolos_cell::main!(main, heap: 4 << 20);

const LIMIT: u64 = 16 << 20;
/// The kernel and all memory are mapped there, but not for cells.
const KERNEL_ADDRESS: u64 = 0x20_0000;
const PAGE_FAULT: ExitReason = ExitReason::Fault(14);
const PROTECTION_FAULT: ExitReason = ExitReason::Fault(13);
const FINE: ExitReason = ExitReason::Exited(0);

struct Attempt {
    name: &'static str,
    run: fn(&Handle),
    expected: ExitReason,
}

const fn attempt(name: &'static str, run: fn(&Handle), expected: ExitReason) -> Attempt {
    Attempt {
        name,
        run,
        expected,
    }
}

const ATTEMPTS: &[Attempt] = &[
    attempt("echo", echo, FINE),
    attempt("read-kernel", |_| read(KERNEL_ADDRESS), PAGE_FAULT),
    attempt("read-null", |_| read(8), PAGE_FAULT),
    attempt("read-tables", read_tables, PROTECTION_FAULT),
    attempt(
        "write-code",
        |_| write(main as *const () as u64),
        PAGE_FAULT,
    ),
    attempt(
        "write-constant",
        |_| write(ATTEMPTS.as_ptr() as u64),
        PAGE_FAULT,
    ),
    attempt("run-data", run_data, PAGE_FAULT),
    attempt("stack-overflow", |_| recurse(0), PAGE_FAULT),
    attempt("jump-kernel", |_| jump(KERNEL_ADDRESS), PAGE_FAULT),
    attempt("jump-noncanonical", |_| jump(1 << 47), PROTECTION_FAULT),
    // SAFETY: These are expected to end the cell.
    attempt("cli", |_| unsafe { asm!("cli") }, PROTECTION_FAULT),
    attempt("hlt", |_| unsafe { asm!("hlt") }, PROTECTION_FAULT),
    attempt(
        "port",
        |_| unsafe { asm!("out 0x64, al", in("al") 0xFEu8) },
        PROTECTION_FAULT,
    ),
    attempt(
        "cr3",
        |_| unsafe { asm!("mov rax, cr3", out("rax") _) },
        PROTECTION_FAULT,
    ),
    attempt(
        "wrmsr",
        |_| unsafe { asm!("wrmsr", in("ecx") 0, in("eax") 0, in("edx") 0) },
        PROTECTION_FAULT,
    ),
    attempt(
        "fake-timer",
        |_| unsafe { asm!("int 0x20") },
        PROTECTION_FAULT,
    ),
    attempt(
        "fake-fault",
        |_| unsafe { asm!("int 14") },
        PROTECTION_FAULT,
    ),
    attempt(
        "divide",
        |_| unsafe { asm!("div {0:e}", in(reg) 0, inout("eax") 1 => _, out("edx") _) },
        ExitReason::Fault(0),
    ),
    attempt(
        "undefined",
        |_| unsafe { asm!("ud2") },
        ExitReason::Fault(6),
    ),
    attempt("flags", strange_flags, FINE),
    attempt("panic", |_| panic!("on purpose"), ExitReason::Exited(101)),
    attempt("no-rights", no_rights, FINE),
    attempt("bad-pointers", bad_pointers, FINE),
    attempt("memory-limit", memory_limit, FINE),
    attempt("shared-memory", shared_memory, FINE),
    attempt("threads", threads, FINE),
    attempt("random-calls", random_calls, ExitReason::Killed),
    attempt("random-calls-2", random_calls, ExitReason::Killed),
    attempt(
        "endless",
        |_| loop {
            core::hint::spin_loop()
        },
        ExitReason::Killed,
    ),
];

fn main() {
    // Only the first cell has boot information.
    let info = Handle::given(first::BOOT_INFO);
    if info.size().is_ok() {
        check_all(&info)
    } else {
        core::mem::forget(info);
        misbehave()
    }
}

fn check_all(info: &Handle) {
    let spawner = Handle::given(first::SPAWNER);
    let power = Handle::given(first::POWER);
    let info = evolos_cell::text(info).unwrap();
    let module = |file| {
        let mut names = info.lines().filter_map(|line| line.strip_prefix("module "));
        let position = names.position(|name| name == file).unwrap();
        Handle::given(first::MODULES + position as u32)
    };
    let image = module("MANAGER.ELF");
    let interpreter = module("DRIVER.ELF");

    let mut failed = 0;
    for (index, attempt) in ATTEMPTS.iter().enumerate() {
        let result = check(&spawner, &image, index as u8, attempt);
        if result == Ok(Some(attempt.expected)) {
            log!("ok {}", attempt.name);
        } else {
            failed += 1;
            log!("FAILED {}: {result:?}", attempt.name);
        }
    }
    let echoes = || {
        let echo = &ATTEMPTS[0];
        check(&spawner, &image, 0, echo) == Ok(Some(echo.expected))
    };
    for program in programs::ALL {
        let result = programs::check(&spawner, &interpreter, program, echoes);
        if result == Ok(Some(program.expected)) {
            log!("ok {}", program.name);
        } else {
            failed += 1;
            log!("FAILED {}: {result:?}", program.name);
        }
    }
    failed += devices::check(&info);
    // Everything the cells used must have come back.
    for _ in 0..200 {
        if !echoes() {
            failed += 1;
            log!("FAILED repeated start");
            break;
        }
    }
    if failed == 0 {
        log!("PROBE PASSED");
    } else {
        log!("PROBE FAILED: {failed}");
    }
    let _ = power.power(PowerAction::Shutdown);
}

/// Returns the cell and the channel to it.
fn start(spawner: &Handle, image: &Handle, name: &str) -> Result<(Handle, Handle), Error> {
    let (own, other) = Handle::channel()?;
    let cell = spawner.spawn(Spawn {
        name,
        image,
        priority: Priority::Interactive,
        memory_limit: LIMIT,
        handles: vec![other],
    })?;
    Ok((cell, own))
}

fn check(
    spawner: &Handle,
    image: &Handle,
    index: u8,
    attempt: &Attempt,
) -> Result<Option<ExitReason>, Error> {
    let (cell, own) = start(spawner, image, attempt.name)?;
    own.send(&[index], None)?;
    if index == 0 {
        wait(&[&own], Some(Duration::from_secs(5)))?;
        assert!(own.receive()?.unwrap().0 == b"echo");
    }
    if attempt.name == "shared-memory" {
        let memory = Handle::memory(8192)?;
        let words = memory.map(true)?.cast::<u32>();
        own.send(b"", Some((memory, Rights::READ)))?;
        wait(&[&own], Some(Duration::from_secs(5)))?;
        own.receive()?;
        // SAFETY: The memory was just mapped with room for the word.
        unsafe { AtomicU32::from_ptr(words.add(1024)).store(77, Ordering::Release) }
        own.send(b"", None)?;
    }
    let time = if attempt.expected == ExitReason::Killed {
        Duration::from_millis(1500)
    } else {
        Duration::from_secs(20)
    };
    if wait(&[&cell], Some(time)).is_err() {
        cell.kill()?;
        wait(&[&cell], Some(Duration::from_secs(5)))?;
    }
    cell.ending()
}

fn misbehave() {
    let parent = Handle::given(1);
    wait(&[&parent], None).unwrap();
    let (message, _) = parent.receive().unwrap().unwrap();
    (ATTEMPTS[usize::from(message[0])].run)(&parent)
}

fn echo(parent: &Handle) {
    parent.send(b"echo", None).unwrap();
}

fn read(address: u64) {
    // SAFETY: Expected to end the cell.
    black_box(unsafe { (address as *const u64).read_volatile() });
}

fn write(address: u64) {
    // SAFETY: Expected to end the cell.
    unsafe { (address as *mut u8).write_volatile(0) }
}

fn read_tables(_: &Handle) {
    let mut table = [0u8; 10];
    // SAFETY: Room for the result. The processor forbids it if it can,
    // otherwise the address must at least lead nowhere.
    unsafe {
        asm!("sidt [{}]", in(reg) &mut table);
        let address = u64::from_le_bytes(table[2..].try_into().unwrap());
        log!("the interrupt table is at {address:#x}");
        (address as *mut u64).write_volatile(0);
    }
}

fn run_data(_: &Handle) {
    let code = Box::new([0xC3u8; 16]);
    // SAFETY: Expected to end the cell.
    unsafe { asm!("call {}", in(reg) code.as_ptr()) }
}

#[expect(unconditional_recursion)]
fn recurse(depth: u64) {
    let block = black_box([depth; 64]);
    recurse(depth + 1);
    black_box(block);
}

fn jump(address: u64) {
    // SAFETY: Expected to end the cell.
    unsafe { asm!("jmp {}", in(reg) address, options(noreturn)) }
}

/// Direction, alignment check and trap flags must not reach the kernel.
fn strange_flags(_: &Handle) {
    let handle = Handle::memory(4096).unwrap();
    for _ in 0..1000 {
        // SAFETY: Asks for the size with unusual flags and restores them.
        let size: u64 = unsafe {
            let size;
            asm!(
                "pushfq",
                "or qword ptr [rsp], 0x40400",
                "popfq",
                "int 0x80",
                "pushfq",
                "and qword ptr [rsp], ~0x40400",
                "popfq",
                inlateout("rax") Call::MemorySize as u64 => size,
                in("rdi") u64::from(handle.number()),
            );
            size
        };
        assert_eq!(size, 4096);
    }
}

fn no_rights(parent: &Handle) {
    for number in 2..300 {
        let guess = core::mem::ManuallyDrop::new(Handle::given(number));
        assert_eq!(guess.size(), Err(Error::BadHandle));
        assert_eq!(guess.ports(0x60, 1).err(), Some(Error::BadHandle));
    }
    assert_eq!(parent.power(PowerAction::Shutdown), Err(Error::WrongType));
    assert_eq!(
        parent.device_memory(0, 4096, false).err(),
        Some(Error::WrongType)
    );
    assert_eq!(parent.dma_memory(4096).err(), Some(Error::WrongType));
    let weak = parent.duplicate(Rights::READ).unwrap();
    assert_eq!(weak.send(b"x", None), Err(Error::Denied));
    assert_eq!(weak.duplicate(Rights::ALL).err(), Some(Error::Denied));
    let memory = Handle::memory(4096).unwrap();
    assert_eq!(memory.physical(), Err(Error::Denied));
    let constant = memory.duplicate(Rights::READ).unwrap();
    assert!(constant.map(true).is_err());
    assert!(constant.map(false).is_ok());
}

fn bad_pointers(parent: &Handle) {
    let bad = Error::BadAddress.encode();
    let constant = main as *const () as u64;
    for address in [
        0,
        KERNEL_ADDRESS,
        1 << 47,
        u64::MAX - 5,
        u64::MAX << 47,
        0x7FFF_FFFF_FFF0,
    ] {
        // SAFETY: The kernel must refuse all of these.
        unsafe {
            assert_eq!(raw_call(Call::Log as u64, [address, 64, 0, 0, 0, 0]), bad);
            assert_eq!(
                raw_call(Call::ChannelCreate as u64, [address, 0, 0, 0, 0, 0]),
                bad
            );
            let thread = raw_call(Call::ThreadCreate as u64, [address, constant, 0, 0, 0, 0]);
            assert_eq!(thread, bad);
        }
    }
    // SAFETY: The kernel must not write to memory the cell itself cannot write.
    unsafe {
        assert_eq!(
            raw_call(Call::ChannelCreate as u64, [constant, 0, 0, 0, 0, 0]),
            bad
        );
        assert_eq!(raw_call(999, [0; 6]), Error::UnknownCall.encode());
    }
    let number = u64::from(parent.number());
    // SAFETY: Longer than allowed, so nothing is read.
    let long = unsafe { raw_call(Call::Send as u64, [number, constant, 1 << 40, 0, 0, 0]) };
    assert_eq!(long, Error::TooLarge.encode());
}

fn memory_limit(_: &Handle) {
    let mut parts = Vec::new();
    loop {
        match Handle::memory(1 << 20) {
            Ok(part) => parts.push(part),
            Err(error) => {
                assert_eq!(error, Error::Limit);
                break;
            }
        }
    }
    assert!(parts.len() < 16);
    let count = parts.len();
    parts.clear();
    for _ in 0..count {
        parts.push(Handle::memory(1 << 20).unwrap());
    }
    let mut channels = Vec::new();
    while let Ok(pair) = Handle::channel() {
        channels.push(pair);
    }
    assert!(channels.len() < 128);
}

fn shared_memory(parent: &Handle) {
    let limit = Some(Duration::from_secs(5));
    wait(&[parent], limit).unwrap();
    let memory = parent.receive().unwrap().unwrap().1.unwrap();
    assert_eq!(memory.map(true), Err(Error::Denied));
    let words = memory.map(false).unwrap().cast::<u32>();
    // SAFETY: Just mapped with room for the word.
    let word = unsafe { AtomicU32::from_ptr(words.add(1024)) };
    assert_eq!(word.load(Ordering::Acquire), 0);
    parent.send(b"", None).unwrap();
    wait(&[parent], limit).unwrap();
    assert_eq!(word.load(Ordering::Acquire), 77);
}

/// More threads than processors, all of them with their own numbers in the
/// extended registers.
fn threads(_: &Handle) {
    const COUNT: u32 = 16;
    let done = Arc::new(AtomicU32::new(0));
    let sum = Arc::new(AtomicU64::new(0));
    let begin = now();
    for index in 1..=COUNT {
        let (done, sum) = (done.clone(), sum.clone());
        spawn_thread(64 << 10, move || {
            let mut values = [f64::from(index); 8];
            for round in 0..300_000 {
                for value in &mut values {
                    *value = black_box(*value + 1.0);
                }
                if round % 50_000 == 0 {
                    evolos_cell::sleep(Duration::from_millis(1));
                }
            }
            assert!(
                values
                    .iter()
                    .all(|&value| value == f64::from(index) + 300_000.0)
            );
            sum.fetch_add(values[7] as u64, Ordering::Relaxed);
            done.fetch_add(1, Ordering::Release);
            futex_wake(&done, 1);
        })
        .unwrap();
    }
    loop {
        let finished = done.load(Ordering::Acquire);
        if finished == COUNT {
            break;
        }
        futex_wait(&done, finished, Some(Duration::from_secs(10))).unwrap();
    }
    let expected = u64::from(COUNT * (COUNT + 1) / 2 + COUNT * 300_000);
    assert_eq!(sum.load(Ordering::Relaxed), expected);
    log!(
        "{}",
        format!("{COUNT} threads in {} ms", (now() - begin).as_millis())
    );
}

fn random_calls(_: &Handle) {
    let scratch = Handle::memory(1 << 16).unwrap();
    let place = scratch.map(true).unwrap() as u64;
    let mut state = now().as_nanos() as u64 | 1;
    let mut random = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    // Exit, log and thread exit would only end this or flood the log.
    let allowed: Vec<u64> = (2..40).filter(|&number| number != 14).collect();
    let end = now() + Duration::from_secs(60);
    while now() < end {
        for _ in 0..1000 {
            let number = allowed[random() as usize % allowed.len()];
            let mut arguments = [0; 6];
            for argument in &mut arguments {
                *argument = match random() % 8 {
                    0..=2 => random() % 20,
                    3 | 4 => place + random() % (1 << 16),
                    5 => 1 << (random() % 64),
                    6 => u64::MAX - random() % 5000,
                    _ => random(),
                };
            }
            // Would wait forever or kill this thread by choice.
            if matches!(number, 8 | 15) {
                arguments[2] = 0;
            }
            // A thread without a valid place to run ends the cell too early.
            if number == 13 {
                arguments[0] = 0;
            }
            // SAFETY: Can only damage this cell, which has nothing to lose. The
            // addresses point to unused memory.
            unsafe { raw_call(number, arguments) };
        }
    }
    exit(1)
}
