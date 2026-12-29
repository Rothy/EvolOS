//! Wakes the card, hands its program over and stops it again. Nothing here
//! stays in the card when the power goes.

use crate::bytes::Bytes;
use crate::chip::Settings;
use crate::hardware::{Hardware, Host, micros, millis};
use crate::image::{Image, MAX_PIECES};
use crate::registers::*;
use crate::ring::{
    COMMANDS, CONTEXT as CONTEXT_TABLE, FREE, INFO, Rings, SCRATCH, STATUS, USED, store,
};
use alloc::{string::String, vec::Vec};
use evolos_cell::{DeviceMemory, Memory};

const PAGE: usize = 4096;

const LONG_DESCRIPTORS: u32 = 1 << 8;
/// The ring for packets has 2 to the power of 9 places.
const PACKET_PLACES: u32 = 9;
/// The rings for commands have 8 places times 2 to the power of 5.
const COMMAND_PLACES: u8 = 5;
const PACKETS_OF_4_KIB: u32 = 4;

const CONTEXT_SIZE: usize = 1792;
const SCRATCH_SIZE: usize = 1660;
const NEW_CONTEXT_SIZE: usize = 104;
const NEW_PACKETS_OF_4_KIB: u32 = 1 << 16;
const NEW_RINGS: u32 = 1 << 17;
const NEW_DESCRIPTORS: u32 = 0xc_0000;
const NEW_SWAPS: u32 = 1 << 1;
/// Where the settings of the radio are in the scratch table.
const EXTRA: usize = SCRATCH + 16;

const NO_ANSWER: u32 = 0xa5a5_a5a0;

/// Asks the firmware of the PC to leave the card to us.
fn prepare<R: Memory>(card: &Hardware<R, impl Host>) -> Result<(), String> {
    let is_ready = |card: &Hardware<R, _>| {
        card.set(CONFIG, CONFIG_IS_READY);
        let is_ready = card.wait_for(micros(50), micros(10), |card| {
            card.read(CONFIG) & CONFIG_IS_READY != 0
        });
        if is_ready {
            card.set(MAILBOX, MAILBOX_ALIVE);
        }
        is_ready
    };
    if is_ready(card) {
        return Ok(());
    }
    card.set(LINK, LINK_STAYS);
    card.host.pause(millis(1));
    for _ in 0..10 {
        card.set(CONFIG, CONFIG_PREPARE);
        if card.wait_for(millis(150), micros(200), is_ready) {
            return Ok(());
        }
        card.host.pause(millis(25));
    }
    Err("does not get ready".into())
}

fn reset<R: Memory>(card: &Hardware<R, impl Host>) {
    card.set(RESET, RESET_ALL);
    card.host.pause(millis(5));
}

fn start_clock<R: Memory>(card: &Hardware<R, impl Host>) -> Result<(), String> {
    card.set(CONTROL, CONTROL_START);
    let runs = card.wait_for(millis(25), micros(10), |card| {
        card.read(CONTROL) & CONTROL_CLOCK != 0
    });
    match runs {
        true => Ok(()),
        false => Err("does not start its clock".into()),
    }
}

fn wake<R: Memory>(card: &Hardware<R, impl Host>) -> Result<(), String> {
    card.set(CHICKEN, CHICKEN_NO_L0S);
    card.set(HPET, HPET_VALUE);
    card.set(CONFIG, CONFIG_WAKE);
    card.set(BUS, BUS_NO_L0S);
    start_clock(card)
}

/// Lets the parts of the card turn their power off while they rest.
fn save_power<R: Memory>(card: &Hardware<R, impl Host>) -> Result<(), String> {
    let change = |change: fn(u32) -> u32| {
        card.hold()?;
        card.write_part(part::POWER, change(card.read_part(part::POWER)));
        card.release();
        card.host.pause(micros(20));
        Ok::<(), String>(())
    };
    change(|power| power | part::POWER_ACTIVE)?;
    change(|power| power | part::POWER_GATES | part::POWER_SLEEP)?;
    change(|power| power & !part::POWER_ACTIVE)
}

/// Without this, an old card keeps parts of a former state over the reset.
fn forget_state<R: Memory>(card: &Hardware<R, impl Host>) -> Result<(), String> {
    let state = card.read_part(part::POWER_DEBUG);
    if state == NO_ANSWER || state & part::POWER_PERSISTS == 0 {
        return Ok(());
    }
    if card.read_part(part::PROTECTION) & part::PROTECTION_ON != 0 {
        return Err("keeps an old state and does not let go of it".into());
    }
    card.write_part(part::POWER_DEBUG, state & !part::POWER_PERSISTS);
    Ok(())
}

/// Brings the card from any state into a known one.
pub fn start_card<R: Memory>(
    card: &Hardware<R, impl Host>,
    settings: Settings,
) -> Result<(), String> {
    card.write(CAUSES_WANTED, 0);
    card.write(CAUSES, u32::MAX);
    card.write(TRANSFERS, u32::MAX);
    prepare(card)?;
    if !settings.is_new {
        forget_state(card)?;
    }
    reset(card);
    if !settings.is_new && settings.is_inside {
        start_clock(card)?;
        save_power(card)?;
        reset(card);
    }
    wake(card)?;
    card.hold()?;
    card.write_part(card.moved(part::INTERRUPTS), part::INTERRUPTS_BY_MESSAGE);
    card.release();
    card.set(CONTROL, CONTROL_SWITCH_WAKES);
    check_switch(card)
}

pub fn check_switch<R: Memory>(card: &Hardware<R, impl Host>) -> Result<(), String> {
    match is_switched_off(card.registers()) {
        true => Err("is switched off with a switch or a key of this PC".into()),
        false => Ok(()),
    }
}

/// Works also while the program of the card does not run.
pub fn is_switched_off(registers: &impl Memory) -> bool {
    registers.read::<u32>(CONTROL) & CONTROL_RADIO_ALLOWED == 0
}

/// Tells an old card which radio it has.
fn describe_radio<R: Memory>(card: &Hardware<R, impl Host>, revision: u32, radio: u32) {
    let bits = |value: u32, from: u32| value >> from & 3;
    let chip =
        bits(revision, 0) << 2 | bits(radio, 0) << 10 | bits(radio, 4) << 12 | bits(radio, 2) << 14;
    card.write(CONFIG, card.read(CONFIG) & !CONFIG_CHIP | chip);
}

/// Copies the pieces into the memory of the card and returns the table with
/// their addresses, and where the loader is.
fn copy_program<H: Host>(host: &H, image: &Image) -> Option<(Vec<u8>, u64)> {
    let room = |piece: &[u8]| piece.len().next_multiple_of(PAGE);
    let all = image.pieces().map(room).sum::<usize>() + room(image.loader);
    let memory = host.memory(all)?;
    let mut end = 0;
    let mut place = |piece: &[u8]| {
        store(&memory, end, piece);
        let address = memory.bus() + end as u64;
        end += room(piece);
        address
    };
    let mut table = Bytes::default();
    let groups = [
        &image.main_processor,
        &image.radio_processor,
        &image.swapped,
    ];
    for (index, group) in groups.into_iter().enumerate() {
        table = group
            .iter()
            .fold(table, |table, piece| table.u64(place(piece)));
        table = table.until((index + 1) * MAX_PIECES * 8);
    }
    let loader = place(image.loader);
    Some((table.0, loader))
}

/// Starts the program. The card tells when it runs.
pub fn start_program<R: Memory, H: Host>(
    card: &Hardware<R, H>,
    settings: Settings,
    rings: &Rings<H::Memory>,
    image: &Image,
) -> Result<(), String> {
    let revision = card.read(REVISION);
    // The step is in the lowest bits, but the card wants it two further up.
    let kind = (revision & 0xfff0 | (revision & 3) << 2) as u16;
    card.write(CAUSES, u32::MAX);
    card.write(HOST_FLAGS_CLEAR, HOST_RADIO_OFF);
    card.write(HOST_FLAGS_CLEAR, HOST_NO_COMMANDS);
    card.write(CAUSES, u32::MAX);
    wake(card)?;
    if !settings.is_new {
        describe_radio(card, revision, image.radio);
    }
    card.write_byte(GATHER, GATHER_TIME);
    card.set(SHADOW, SHADOW_ON);
    let no_memory = "gets no memory for its program";
    let (program, loader) = copy_program(&card.host, image).ok_or(no_memory)?;
    match settings.is_new {
        true => {
            if image.loader.is_empty() {
                return Err("has a program without a loader".into());
            }
            describe_to_new(rings, settings, kind, &program);
            card.write_address(NEW_CONTEXT, rings.bus(CONTEXT_TABLE));
            card.write_address(LOADER, loader);
            card.write(LOADER_SIZE, image.loader.len() as u32);
            card.set(NEW_BOOT, NEW_BOOT_START);
        }
        false => {
            describe_to_old(rings, kind, &program);
            card.write_address(CONTEXT, rings.bus(CONTEXT_TABLE));
        }
    }
    card.hold()?;
    match (settings.is_new, settings.is_inside) {
        (_, false) => card.write(LATENCY, LATENCY_AT_START),
        (false, true) => {
            card.write_part(part::LATENCY_ON, part::LATENCY_ALL);
            card.write_part(part::LATENCY, LATENCY_AT_START);
        }
        (true, true) => {}
    }
    card.write_part(card.moved(part::RUN), 1);
    card.release();
    Ok(())
}

fn describe_to_old<M: DeviceMemory>(rings: &Rings<M>, kind: u16, program: &[u8]) {
    let flags = LONG_DESCRIPTORS | PACKET_PLACES << 4 | PACKETS_OF_4_KIB << 9;
    let context = Bytes::default()
        .u16(kind)
        .u16(0)
        .u16(CONTEXT_SIZE as u16 / 4)
        .until(8)
        .u32(flags)
        .until(24)
        .u64(rings.bus(FREE))
        .u64(rings.bus(USED))
        .u64(rings.bus(STATUS))
        .u64(rings.bus(COMMANDS))
        .u8(COMMAND_PLACES)
        .until(192)
        .put(program)
        .until(CONTEXT_SIZE);
    rings.write_table(CONTEXT_TABLE, &context.0);
}

fn describe_to_new<M: DeviceMemory>(
    rings: &Rings<M>,
    settings: Settings,
    kind: u16,
    program: &[u8],
) {
    let swaps = if settings.swaps { NEW_SWAPS } else { 0 };
    let scratch = Bytes::default()
        .u16(kind)
        .u16(0)
        .u16(SCRATCH_SIZE as u16 / 4)
        .until(8)
        .u32(NEW_PACKETS_OF_4_KIB | NEW_RINGS | NEW_DESCRIPTORS | swaps)
        .until(48)
        .u64(rings.bus(FREE))
        .until(124)
        .put(program)
        .until(SCRATCH_SIZE);
    rings.write_table(SCRATCH, &scratch.0);
    let context = Bytes::default()
        .until(8)
        .u64(rings.bus(INFO))
        .u64(rings.bus(STATUS))
        .u64(rings.bus(INFO + 2048))
        .u64(rings.bus(INFO + 3072))
        .until(52)
        .u64(rings.bus(COMMANDS))
        .u64(rings.bus(USED))
        .u16(COMMAND_PLACES.into())
        .u16(PACKET_PLACES as u16)
        .until(88)
        .u64(rings.bus(SCRATCH))
        .u32(SCRATCH_SIZE as u32)
        .until(NEW_CONTEXT_SIZE);
    rings.write_table(CONTEXT_TABLE, &context.0);
}

/// Hands the settings of the radio over, if there are any for this card. The
/// card waits for the bell either way, and it has to stay awake for that.
pub fn give_extra<R: Memory, H: Host>(
    card: &Hardware<R, H>,
    rings: &Rings<H::Memory>,
    pieces: &[&[u8]],
) -> Result<(), String> {
    if !pieces.is_empty() {
        let all = pieces.concat();
        let memory = card.host.memory(all.len());
        let memory = memory.ok_or("gets no memory for its settings")?;
        store(&memory, 0, &all);
        let place = Bytes::default().u64(memory.bus()).u32(all.len() as u32);
        rings.write_table(EXTRA, &place.0);
    }
    card.write_part(card.moved(part::BELL), part::BELL_EXTRA);
    Ok(())
}

/// The card stops to write into the memory of the PC.
pub fn stop<R: Memory>(card: &Hardware<R, impl Host>) {
    card.write(CAUSES_WANTED, 0);
    if card.hold().is_ok() {
        let (receive, state) = match card.is_new {
            true => (part::RECEIVE_NEW, part::RECEIVE_STATE_NEW),
            false => (part::RECEIVE, part::RECEIVE_STATE),
        };
        card.write_part(receive, 0);
        card.wait_for(millis(10), micros(10), |card| {
            card.read_part(state) & part::RECEIVE_IS_IDLE != 0
        });
        card.release();
    }
    card.set(LINK, LINK_STAYS);
    card.set(CONFIG, CONFIG_PREPARE | CONFIG_WAKE_UP_PC);
    card.host.pause(millis(1));
    card.clear(LINK, LINK_STAYS);
    card.host.pause(millis(5));
    card.set(RESET, RESET_QUIET_BUS);
    card.wait_for(micros(100), micros(10), |card| {
        card.read(RESET) & RESET_BUS_IS_QUIET != 0
    });
    card.clear(CONTROL, CONTROL_START);
    reset(card);
    card.write(CAUSES_WANTED, 0);
    let _ = prepare(card);
}
