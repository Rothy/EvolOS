//! Wakes the card, copies a program into it and stops it again. Nothing here
//! stays in the card when the power goes.

use crate::chip::Settings;
use crate::image::Program;
use crate::registers::*;
use crate::ring::{KEEP_WARM as WARM_TABLE, LENGTHS, LOAD, Rings, STATUS, start_queue};
use alloc::string::String;
use core::sync::atomic::{Ordering, fence};
use evolos_cell::{DeviceMemory, Memory};
use evolos_intel_wifi::hardware::{Hardware, Host, micros, millis};
use evolos_intel_wifi::ring::store;
use evolos_intel_wifi::wake::{check_switch, prepare, sleep, start_clock};

/// The card finds these addresses only with a hint.
const FAR: core::ops::RangeInclusive<u32> = 0x4_0000..=0x5_7fff;

/// Where the queues keep their state, in the memory of the card.
const STATES: core::ops::Range<u32> = 0x600..0x808;
const FRAMES_AT_ONCE: u32 = 64;
/// The buffer in the card for commands.
const FOR_COMMANDS: u32 = 7;
const QUEUE_MAY_CHANGE: u32 = 1 << 19;
const QUEUE_IS_ON: u32 = 0x017f_0000 | 1 << 4 | 1 << 3;

fn change<R: Memory>(card: &Hardware<R, impl Host>, part: u32, change: impl Fn(u32) -> u32) {
    card.write_part(part, change(card.read_part(part)));
}

fn reset<R: Memory>(card: &Hardware<R, impl Host>) {
    card.write(RESET, RESET_ALL);
    card.host.pause(millis(5));
}

fn wake<R: Memory>(card: &Hardware<R, impl Host>, settings: Settings) -> Result<(), String> {
    card.set(CHICKEN, CHICKEN_NO_L0S_TIMER);
    card.set(CHICKEN, CHICKEN_NO_L0S);
    card.set(HPET, HPET_VALUE);
    card.set(CONFIG, CONFIG_WAKE);
    card.set(BUS, BUS_NO_L0S);
    start_clock(card)?;
    card.awake(|card| {
        if settings.needs_clock {
            // The card wants to be asked twice, before and after.
            let ask = || [(); 2].map(|()| card.read_part(part::CLOCK));
            ask();
            change(card, part::CLOCK, |clock| clock | part::CLOCK_ALWAYS);
            ask();
        }
        card.write_part(part::CLOCK_ON, part::CLOCK_OF_COPIES);
        card.host.pause(micros(20));
        change(card, part::LINK, |link| link | part::LINK_NO_L1);
        card.write_part(part::PENDING, part::PENDING_SWITCH);
    })
}

/// Brings the card from any state into a known one.
pub fn start_card<R: Memory>(
    card: &Hardware<R, impl Host>,
    settings: Settings,
) -> Result<(), String> {
    card.write(CAUSES_WANTED, 0);
    card.write(TRANSFERS, u32::MAX);
    card.write(CAUSES, u32::MAX);
    prepare(card)?;
    reset(card);
    wake(card, settings)?;
    check_switch(card)
}

/// Tells the card which radio it has.
fn describe_radio<R: Memory>(card: &Hardware<R, impl Host>, radio: u32) {
    let bits = |from: u32| radio >> from & 3;
    let chip = card.read(REVISION) & 0xf | bits(0) << 10 | bits(4) << 12 | bits(2) << 14;
    card.write(CONFIG, card.read(CONFIG) & !CONFIG_CHIP | chip);
}

fn stop_receiving<R: Memory>(card: &Hardware<R, impl Host>) -> Result<(), String> {
    card.awake(|card| {
        card.write(RECEIVE, 0);
        card.wait_for(millis(10), micros(10), |card| {
            card.read(RECEIVE_STATE) & RECEIVE_IS_IDLE != 0
        });
    })
}

fn show_rings<R: Memory, H: Host>(
    card: &Hardware<R, H>,
    settings: Settings,
    rings: &Rings<H::Memory>,
) -> Result<(), String> {
    stop_receiving(card)?;
    card.awake(|card| {
        for register in [RECEIVE_INNER_END, RECEIVE_FLUSH, RECEIVE_NEXT, RECEIVE_END] {
            card.write(register, 0);
        }
        card.write(RECEIVE_PLACES, (rings.places() >> 8) as u32);
        card.write(RECEIVE_STATUS, (rings.bus(STATUS) >> 4) as u32);
        card.write(RECEIVE, RECEIVE_ON);
        card.write_byte(GATHER, GATHER_TIME);
        if settings.needs_clock {
            card.set(GATHER, GATHER_IN_CARD);
        }
    })?;
    card.write(RECEIVE_END, 8);
    card.awake(|card| {
        card.write_part(part::QUEUES_RUN, 0);
        card.write(KEEP_WARM, (rings.bus(WARM_TABLE) >> 4) as u32);
        rings.show_queues(card);
        change(card, part::QUEUES_CONTROL, |it| it | part::QUEUES_AUTOMATIC);
    })
}

/// Lets the card copy one part of its program.
fn load<R: Memory, H: Host>(
    card: &Hardware<R, H>,
    memory: &H::Memory,
    address: u32,
    data: &[u8],
) -> Result<(), String> {
    store(memory, 0, data);
    fence(Ordering::SeqCst);
    let is_far = FAR.contains(&address);
    let bus = memory.bus();
    card.awake(|card| {
        if is_far {
            change(card, part::LOADER, |it| it | part::LOADER_FAR);
        }
        card.write(channel(LOADING), 0);
        card.write(LOADING_TO, address);
        card.write(LOADING_FROM, bus as u32);
        let high = (bus >> 32) as u32;
        card.write(LOADING_LENGTH, high << 28 | data.len() as u32);
        card.write(LOADING_STATE, LOADING_IS_READY);
        card.write(channel(LOADING), CHANNEL_ON | CHANNEL_TELLS);
    })?;
    let is_there = card.wait_for(millis(1000), micros(10), |card| {
        card.read(CAUSES) & COPIED != 0
    });
    card.write(TRANSFERS, TRANSFERS_COPIED);
    card.write(CAUSES, COPIED);
    if is_far {
        card.awake(|card| change(card, part::LOADER, |it| it & !part::LOADER_FAR))?;
    }
    match is_there {
        true => Ok(()),
        false => Err("does not take its program".into()),
    }
}

/// Starts a program. The card tells when it runs.
pub fn start_program<R: Memory, H: Host>(
    card: &Hardware<R, H>,
    settings: Settings,
    rings: &mut Rings<H::Memory>,
    radio: u32,
    program: &Program,
) -> Result<(), String> {
    card.write(CAUSES, u32::MAX);
    wake(card, settings)?;
    card.awake(|card| change(card, part::POWER, |power| power & !part::POWER_SOURCE))?;
    describe_radio(card, radio);
    card.awake(|card| {
        change(card, part::POWER, |power| {
            power | part::POWER_NO_EARLY_RESET
        })
    })?;
    rings.start_over();
    show_rings(card, settings, rings)?;
    card.set(SHADOW, SHADOW_ON);
    card.write(HOST_FLAGS_CLEAR, HOST_RADIO_OFF);
    card.write(HOST_FLAGS_CLEAR, HOST_NO_COMMANDS);
    card.write(CAUSES, u32::MAX);
    // The card may miss the first one.
    card.write(HOST_FLAGS_CLEAR, HOST_RADIO_OFF);
    card.write(HOST_FLAGS_CLEAR, HOST_RADIO_OFF);
    for (address, piece) in &program.pieces {
        for (index, part) in piece.chunks(LOAD).enumerate() {
            load(card, &rings.load, address + (index * LOAD) as u32, part)?;
        }
    }
    card.write(RESET, 0);
    Ok(())
}

/// Lets the queues run. `states` is the place in the card that its program
/// named.
pub fn start_queues<R: Memory, H: Host>(
    card: &Hardware<R, H>,
    rings: &Rings<H::Memory>,
    states: u32,
) -> Result<(), String> {
    card.awake(|card| {
        card.write(INNER_WRITE_ADDRESS, states + STATES.start);
        for _ in STATES.step_by(4) {
            card.write(INNER_WRITE, 0);
        }
        let lengths = rings.bus(LENGTHS) >> 10;
        card.write_part(part::QUEUES_LENGTHS, lengths as u32);
        card.write_part(part::QUEUES_CHAINED, 0);
        start_queue(card, 0);
        card.write_part(part::COMMANDS_STATE, QUEUE_MAY_CHANGE);
        change(card, part::QUEUES_JOINING, |queues| queues & !1);
        card.write_part(part::COMMANDS_NEXT, 0);
        card.write(INNER_WRITE_ADDRESS, states + STATES.start);
        card.write(INNER_WRITE, 0);
        card.write(INNER_WRITE, FRAMES_AT_ONCE << 16 | FRAMES_AT_ONCE);
        card.write_part(part::COMMANDS_STATE, QUEUE_IS_ON | FOR_COMMANDS);
        change(card, part::QUEUES_ON, |queues| queues | 1);
        card.write_part(part::QUEUES_RUN, 0xff);
        for number in 0..CHANNELS {
            card.write(channel(number), CHANNEL_ON | CHANNEL_WITH_CREDIT);
        }
        card.set(SEND_CHICKEN, SEND_CHICKEN_RETRY);
        change(card, part::LINK, |link| link & !part::LINK_NO_L1);
    })
}

/// The card stops to read and to write the memory of the PC.
pub fn stop<R: Memory>(card: &Hardware<R, impl Host>) {
    card.write(CAUSES_WANTED, 0);
    // A card that does not wake up gets the reset at the end nevertheless.
    let _ = card.awake(|card| {
        card.write_part(part::QUEUES_RUN, 0);
        for number in 0..CHANNELS {
            card.write(channel(number), 0);
            card.wait_for(millis(4), micros(20), |card| {
                card.read(CHANNEL_STATE) & channel_is_idle(number) != 0
            });
        }
    });
    let _ = stop_receiving(card);
    let _ = card.awake(|card| card.write_part(part::CLOCK_OFF, part::CLOCK_OF_COPIES));
    card.host.pause(micros(5));
    sleep(card);
    reset(card);
    card.write(CAUSES_WANTED, 0);
    let _ = prepare(card);
}
