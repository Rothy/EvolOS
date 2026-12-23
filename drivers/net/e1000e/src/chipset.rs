//! Cards that are part of the chipset. The firmware of the PC uses them too,
//! and may have put them to sleep.

use crate::{phy::*, registers::*};
use core::time::Duration;
use evolos_cell::Memory;

/// Kilobytes of the memory in the card that are for receiving.
const RECEIVE_MEMORY: u32 = 26;

const POWER_UP_TIME: u32 = 3 << 26;
const POWER_UP_50_MS: u32 = 2 << 26;
const SMBUS_WITHOUT_POWER: u32 = 1 << 5;
const HAS_OEM_BITS: u32 = 1 << 27;
/// Without it, a reset may block the card until the PC is switched off.
const NO_COMBINED_READS: u32 = 1 << 13;
const NO_GIGABIT: u32 = 1 << 6;
const LOW_POWER: u32 = 1 << 1;

const PHY_FORCE_SMBUS: u16 = 1;
const PHY_HOST_WAKE: u16 = 1 << 4;
const PHY_LOW_POWER: u16 = 1 << 2;
const PHY_NO_GIGABIT: u16 = 1 << 6;
const PHY_RESTART: u16 = 1 << 10;
const SLEEP_START: u16 = 1;
const SLEEP_SETTINGS: u16 = 0x1D74;
const CARRIER_ON_SEND: u16 = 1 << 15;
const SLOWER_IF_NEEDED: u16 = 3 << 10;
const CROSSOVER_MODE: u16 = 3 << 9;
const CROSSOVER_AUTOMATIC: u16 = 1 << 10;

const BEACON_8_US: u32 = 7;
const EMI_RECEIVE_CONFIG: u16 = 0xB20C;
const EMI_SLEEP_STATE: u16 = 0x9401;
const ENERGY_EFFICIENT_ON: u16 = 3 << 13;
const GAP: u16 = 0x3FF << 2;
const GIGABIT_GAP: u16 = 0x18 << 2;
const SLOW_GAP: u16 = 0xC023;
const FRAME_GAP: u32 = 0x3FF;

pub fn reset<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) -> Result<(), Reason> {
    // The search for the PHY decides whether the card is awake.
    let _ = wake(card);
    card.with_phy(true, |phy| find_phy(card, phy))?;
    reset_phy(card)?;

    card.write(PBA, RECEIVE_MEMORY);
    card.change(FEXTNVM11, 0, NO_COMBINED_READS);
    card.stop();
    let with_phy = may_reset_phy(card);
    let phy = if with_phy { ctrl::PHY_RESET } else { 0 };
    let command = card.read(CTRL) | ctrl::RESET | phy;
    // The reset is needed even if the firmware keeps the PHY.
    let _ = card.take_phy();
    card.pause(1);
    card.write(CTRL, command);
    card.pause(20);
    card.leave_phy();
    if with_phy {
        finish_phy_reset(card)?;
        if card.has(EXTCNF_CTRL, extcnf::NO_AUTOMATIC_PHY_SETUP) {
            reset_phy(card)?;
        }
    }
    card.no_interrupts();
    card.write(WUFC, 0);
    Ok(())
}

pub fn set_up<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) -> Result<(), Reason> {
    card.change(
        CTRL_EXT,
        0,
        1 << 22 | ctrl_ext::PHY_POWER_DOWN | ctrl_ext::NO_RELAXED_ORDER,
    );
    card.change(TARC[0], 0, 1 << 23 | 1 << 24 | 1 << 26 | 1 << 27);
    card.change(TARC[1], 0, 1 << 24 | 1 << 26 | 1 << 28 | 1 << 30);
    card.change(RFCTL, 0, rfctl::NO_NFS);
    card.change(PBECCSTS, 0, 1 << 16);
    card.change(CTRL, 0, ctrl::MEMORY_ERRORS);
    card.change(GCR, 0x3F, 0);
    for register in TXDCTL {
        card.change(
            register,
            txdctl::WRITE_BACK | txdctl::PREFETCH,
            txdctl::COUNT_DESCRIPTORS | txdctl::WRITE_BACK_EACH | txdctl::MOST_PREFETCH,
        );
    }
    if !may_reset_phy(card) {
        return Ok(());
    }
    card.with_phy(true, |phy| {
        phy.change(CONFIG, 0, CARRIER_ON_SEND | SLOWER_IF_NEEDED)?;
        phy.change(CROSSOVER, CROSSOVER_MODE, CROSSOVER_AUTOMATIC)
    })
}

/// Without it, generation 100 may stop sending.
pub fn limit_requests<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) {
    card.change(IOSFPC, 0, 1 << 16);
    card.change(TARC[0], 3 << 28, 2 << 28);
}

/// The card has a connection of a new speed.
pub fn adapt<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>, status: u32) -> Result<(), Reason> {
    let speed = status & status::SPEED;
    let is_half = status & status::FULL_DUPLEX == 0;
    let is_slowest = speed == status::SPEED_10 && is_half;
    let gap = if is_slowest {
        0xFF
    } else if speed != status::SPEED_1000 && !is_half {
        0x0C
    } else {
        0x08
    };
    card.change(TIPG, FRAME_GAP, gap);
    card.change(FEXTNVM4, 0, BEACON_8_US);
    card.with_phy(true, |phy| {
        phy.write(EMI_ADDRESS, EMI_RECEIVE_CONFIG)?;
        phy.write(EMI_DATA, u16::from(!is_slowest))?;
        if speed != status::SPEED_1000 {
            phy.write(POINTER_GAP, SLOW_GAP)?;
        } else if phy.read(POINTER_GAP)? & GAP < GIGABIT_GAP {
            phy.change(POINTER_GAP, GAP, GIGABIT_GAP)?;
        }
        phy.write(EMI_ADDRESS, EMI_SLEEP_STATE)?;
        phy.read(EMI_DATA)?;
        phy.change(ENERGY_EFFICIENT, ENERGY_EFFICIENT_ON, 0)
    })
}

/// The firmware forbids it while it uses the connection itself.
pub fn may_reset_phy<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) -> bool {
    card.wait_until(30, 10, |card| card.has(FWSM, fwsm::PHY_RESET_ALLOWED))
}

/// Leaves the deep sleep of a PC that was switched off.
fn wake<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) -> Result<(), Reason> {
    if card.has(FWSM, fwsm::HAS_FIRMWARE) {
        card.change(H2ME, h2me::DEEP_SLEEP, h2me::ENFORCE);
        let is_awake = card.wait_until(250, 10, |card| !card.has(FWSM, fwsm::DEEP_SLEEP_CHANGES));
        card.change(H2ME, h2me::ENFORCE, 0);
        return if is_awake {
            Ok(())
        } else {
            Err("does not wake up")
        };
    }
    let result = card.with_phy(true, |phy| {
        switch_phy_on(card);
        if phy.read(SMBUS).is_err() {
            card.change(CTRL_EXT, 0, ctrl_ext::FORCE_SMBUS);
            card.pause(50);
        }
        leave_smbus(card, phy)?;
        let settings = phy.read(DEEP_SLEEP)? & !SLEEP_SETTINGS;
        let _ = phy.write(DEEP_SLEEP, settings);
        let _ = phy.write(DEEP_SLEEP, settings | SLEEP_START);
        card.change(FEXTNVM7, SMBUS_WITHOUT_POWER, 0);
        Ok(())
    });
    reset_phy(card)?;
    card.pause(50);
    result
}

fn switch_phy_on<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) {
    card.change(FEXTNVM3, POWER_UP_TIME, POWER_UP_50_MS);
    card.change(CTRL, ctrl::PHY_POWER, ctrl::PHY_POWER_OVERRIDE);
    card.flush();
    card.pause(1);
    card.change(CTRL, ctrl::PHY_POWER_OVERRIDE, 0);
    card.flush();
    card.wait_until(20, 5, |card| card.has(CTRL_EXT, ctrl_ext::PHY_HAS_POWER));
    card.pause(30);
}

fn leave_smbus<R: Memory, P: Fn(Duration)>(
    card: &Hardware<R, P>,
    phy: &Phy<'_, R, P>,
) -> Result<(), Reason> {
    let setting = phy.read(SMBUS)?;
    // This changes the way to the PHY, so its answer may get lost.
    let _ = phy.write(SMBUS, setting & !PHY_FORCE_SMBUS);
    card.change(CTRL_EXT, ctrl_ext::FORCE_SMBUS, 0);
    Ok(())
}

/// Card and PHY talk over PCI Express or, while the PC sleeps, over SMBus.
/// Both have to use the same.
fn find_phy<R: Memory, P: Fn(Duration)>(
    card: &Hardware<R, P>,
    phy: &Phy<'_, R, P>,
) -> Result<(), Reason> {
    let is_there = || {
        let answers = phy.answers();
        if answers && !card.has(FWSM, fwsm::HAS_FIRMWARE) {
            let _ = leave_smbus(card, phy);
        }
        answers
    };
    if is_there() {
        return Ok(());
    }
    card.change(CTRL_EXT, 0, ctrl_ext::FORCE_SMBUS);
    card.pause(50);
    if is_there() {
        return Ok(());
    }
    if may_reset_phy(card) {
        switch_phy_on(card);
        if is_there() {
            return Ok(());
        }
        card.change(CTRL_EXT, ctrl_ext::FORCE_SMBUS, 0);
        if is_there() {
            return Ok(());
        }
    }
    Err(SILENT)
}

fn reset_phy<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) -> Result<(), Reason> {
    if !may_reset_phy(card) {
        return Ok(());
    }
    card.change(EXTCNF_CTRL, extcnf::NO_AUTOMATIC_PHY_SETUP, 0);
    card.take_phy()?;
    card.change(CTRL, 0, ctrl::PHY_RESET);
    card.flush();
    card.pause(1);
    card.change(CTRL, ctrl::PHY_RESET, 0);
    card.flush();
    card.pause(1);
    card.leave_phy();
    finish_phy_reset(card)
}

fn finish_phy_reset<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) -> Result<(), Reason> {
    card.pause(10);
    // If it takes longer, the first use of the PHY shows whether it works.
    card.wait_until(150, 1, |card| card.has(STATUS, status::INIT_DONE));
    card.change(STATUS, status::INIT_DONE | status::PHY_WAS_RESET, 0);
    card.pause(10);
    card.with_phy(true, |phy| {
        let _ = phy.change(HOST_WAKE, PHY_HOST_WAKE, 0);
        if !card.has(FEXTNVM, HAS_OEM_BITS) {
            return Ok(());
        }
        let mut wanted = PHY_RESTART;
        if card.has(PHY_CTRL, NO_GIGABIT) {
            wanted |= PHY_NO_GIGABIT;
        }
        if card.has(PHY_CTRL, LOW_POWER) {
            wanted |= PHY_LOW_POWER;
        }
        phy.change(OEM, PHY_NO_GIGABIT | PHY_LOW_POWER, wanted)
    })
}
