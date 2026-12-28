//! What the controller has to know about a device and its endpoints.

use alloc::vec::Vec;
use evolos_cell::{DeviceMemory, Memory, Shared};
use evolos_usb::{
    descriptor::{Class, Endpoint, Interface},
    storage,
};

use super::{
    CONTEXT, Controller, DISK_INPUT, DISK_OUTPUT, Device, Fault, HIGH_SPEED, INPUT, REPORTS,
    SLOT_TABLE, TO_THE_PC, kind,
};
use crate::{
    links::Links,
    ring::{PAGE, Ring},
};

/// An endpoint for the controller to open.
pub(super) struct Way {
    pub(super) address: u8,
    pub(super) is_interrupt: bool,
    pub(super) endpoint: Endpoint,
    pub(super) ring: Shared,
}

impl Controller {
    /// An input context with the slot as the controller knows it.
    pub(super) fn start_input(&self, slot: u8) -> Shared {
        let input = self.memory.page(INPUT);
        input.clear(PAGE);
        let current = self.slot_page(slot, CONTEXT);
        for offset in (0..16).step_by(4) {
            let word: u32 = if offset == 12 {
                0
            } else {
                current.read(offset)
            };
            input.at(self.context_bytes).write(offset, word);
        }
        input.write(4, 1u32);
        input
    }

    fn write_control_endpoint(&self, slot: u8, input: Shared, max_packet: u16) {
        const CONTROL: u32 = 4;
        const TRIES: u32 = 3;
        let endpoint = input.at(2 * self.context_bytes);
        let word = u32::from(max_packet) << 16 | CONTROL << 3 | TRIES << 1;
        endpoint.write(4, word);
        endpoint.write(8, self.devices[&slot].control.position());
        endpoint.write(16, 8u32);
    }

    pub(super) fn address(
        &mut self,
        driver: &mut Links,
        slot: u8,
        max_packet: u16,
    ) -> Result<(), Fault> {
        let Device { place, speed, .. } = self.devices[&slot];
        let input = self.start_input(slot);
        input.write(4, 0b11u32);
        let context = input.at(self.context_bytes);
        context.write(0, place.route | u32::from(speed) << 20 | 1 << 27);
        context.write(4, u32::from(place.root) << 16);
        if let Some((hub, port)) = place.translator {
            context.write(8, u32::from(hub) | u32::from(port) << 8);
        }
        self.write_control_endpoint(slot, input, max_packet);
        let table = self.memory.page(SLOT_TABLE);
        let bus = self.slot_page(slot, CONTEXT).bus();
        table.write(usize::from(slot) * 8, bus);
        self.command(driver, kind::ADDRESS_DEVICE, slot, input.bus(), 0)?;
        Ok(())
    }

    pub(super) fn change_max_packet(
        &mut self,
        driver: &mut Links,
        slot: u8,
        max_packet: u16,
    ) -> Result<(), Fault> {
        let input = self.start_input(slot);
        input.write(4, 0b10u32);
        self.write_control_endpoint(slot, input, max_packet);
        self.command(driver, kind::EVALUATE_CONTEXT, slot, input.bus(), 0)?;
        Ok(())
    }

    pub(super) fn open_endpoints(
        &mut self,
        driver: &mut Links,
        slot: u8,
        interfaces: &[Interface],
    ) -> Result<(), Fault> {
        let mut ways = Vec::new();
        for (number, interface) in interfaces.iter().enumerate() {
            let page = self.slot_page(slot, REPORTS + number);
            let from = interface.input;
            let mut input = Way {
                address: from.number | TO_THE_PC,
                is_interrupt: true,
                endpoint: from,
                ring: page,
            };
            if let Class::Storage { output } | Class::Serial { output, .. } = interface.class {
                input.is_interrupt = false;
                input.ring = page.at(DISK_INPUT);
                ways.push(Way {
                    address: output.number,
                    is_interrupt: false,
                    endpoint: output,
                    ring: page.at(DISK_OUTPUT),
                });
            }
            ways.push(input);
        }
        self.configure(driver, slot, &ways)
    }

    pub(super) fn configure(
        &mut self,
        driver: &mut Links,
        slot: u8,
        ways: &[Way],
    ) -> Result<(), Fault> {
        const BULK: u32 = 2;
        const INTERRUPT: u32 = 3;
        const TO_THE_PC: u32 = 4;
        const TRIES: u32 = 3;
        let speed = self.devices[&slot].speed;
        let input = self.start_input(slot);
        let mut added = 1u32;
        let mut last = 1;
        for way in ways {
            let index = endpoint_index(way.address);
            added |= 1 << index;
            last = last.max(index);
            let place = input.at((index as usize + 1) * self.context_bytes);
            let info = way.endpoint;
            let (max_packet, burst) = (u32::from(info.max_packet), u32::from(info.burst));
            let (mut kind, interval, expected) = if way.is_interrupt {
                let expected = (max_packet * (burst + 1)).min(0xFFFF);
                let interval = interval(speed, info.interval);
                (INTERRUPT, interval, expected << 16 | expected)
            } else {
                (BULK, 0, storage::BLOCK as u32)
            };
            if way.address >> 7 != 0 {
                kind |= TO_THE_PC;
            }
            place.write(0, interval << 16);
            place.write(4, max_packet << 16 | burst << 8 | kind << 3 | TRIES << 1);
            place.write(8, Ring::new(way.ring).position());
            place.write(16, expected);
        }
        input.write(4, added);
        let context = input.at(self.context_bytes);
        let word: u32 = context.read(0);
        context.write(0, word & !(31 << 27) | last << 27);
        self.command(driver, kind::CONFIGURE_ENDPOINT, slot, input.bus(), 0)?;
        Ok(())
    }
}

/// Number of the endpoint in the lists of the controller.
pub(super) fn endpoint_index(address: u8) -> u32 {
    u32::from(address & 15) * 2 + u32::from(address >> 7)
}

/// 6.2.3.6: time between two questions, as a power of two of 125 µs.
fn interval(speed: u8, value: u8) -> u32 {
    let value = u32::from(value.max(1));
    if speed >= HIGH_SPEED {
        value.min(16) - 1
    } else {
        (value * 8).ilog2().clamp(3, 10)
    }
}
