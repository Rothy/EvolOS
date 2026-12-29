//! What the controller has to know about a device and its endpoints.

use alloc::vec::Vec;
use evolos_cell::{DeviceMemory, Memory, Shared};
use evolos_usb::{
    descriptor::{Class, Endpoint, Interface},
    storage, stream,
};

use super::{
    CONTEXT, Controller, DISK_INPUT, DISK_OUTPUT, Device, Fault, HIGH_SPEED, INPUT, Loan, Pipe,
    REPORTS, SLOT_TABLE, SUPER_SPEED, TO_THE_PC, capability, kind,
};
use crate::{
    links::Links,
    ring::{PAGE, Ring},
};

/// An endpoint for the controller to open.
pub(super) struct Way {
    pub(super) address: u8,
    pub(super) kind: WayKind,
    pub(super) endpoint: Endpoint,
    /// Of its ring.
    pub(super) position: u64,
}

#[derive(Clone, Copy)]
pub(super) enum WayKind {
    Bulk,
    Interrupt,
    /// With what [`Flow`](evolos_usb::descriptor::Flow) says about them.
    Isochronous {
        mult: u8,
        bytes: u32,
    },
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
                kind: WayKind::Interrupt,
                endpoint: from,
                position: Ring::new(page).position(),
            };
            if let Class::Storage { output } | Class::Serial { output, .. } = interface.class {
                input.kind = WayKind::Bulk;
                input.position = Ring::new(page.at(DISK_INPUT)).position();
                ways.push(Way {
                    address: output.number,
                    kind: WayKind::Bulk,
                    endpoint: output,
                    position: Ring::new(page.at(DISK_OUTPUT)).position(),
                });
            }
            ways.push(input);
        }
        self.configure(driver, slot, &ways, None)
    }

    /// Opens these endpoints and closes the other one.
    pub(super) fn configure(
        &mut self,
        driver: &mut Links,
        slot: u8,
        ways: &[Way],
        closed: Option<u8>,
    ) -> Result<(), Fault> {
        const ISOCHRONOUS: u32 = 1;
        const BULK: u32 = 2;
        const INTERRUPT: u32 = 3;
        const TO_THE_PC: u32 = 4;
        const TRIES: u32 = 3;
        /// 5.3.9: then the controller finds out the bursts itself.
        const COUNTS_BYTES: u32 = 1 << 4;
        let device = &self.devices[&slot];
        let speed = device.speed;
        let open = device.loan.iter().flat_map(Loan::pipes);
        let mut last = open.map(Pipe::index).max().unwrap_or(1);
        let features: u32 = self.registers.read(capability::FEATURES_2);
        let input = self.start_input(slot);
        let mut added = 1u32;
        for way in ways {
            let index = endpoint_index(way.address);
            added |= 1 << index;
            last = last.max(index);
            let place = input.at((index as usize + 1) * self.context_bytes);
            let info = way.endpoint;
            let (max_packet, burst) = (u32::from(info.max_packet), u32::from(info.burst));
            let mut bursts = 0;
            let (mut kind, interval, expected) = match way.kind {
                WayKind::Interrupt => {
                    let expected = (max_packet * (burst + 1)).min(0xFFFF);
                    let interval = interval(speed, info.interval);
                    (INTERRUPT, interval, expected << 16 | expected)
                }
                WayKind::Bulk => (BULK, 0, storage::BLOCK as u32),
                WayKind::Isochronous { mult, bytes } => {
                    let interval = stream::interval(speed >= HIGH_SPEED, info.interval);
                    if speed >= SUPER_SPEED && features & COUNTS_BYTES == 0 {
                        bursts = u32::from(mult);
                    }
                    let expected = bytes.min(0xFFFF);
                    (ISOCHRONOUS, interval, expected << 16 | expected)
                }
            };
            if way.address >> 7 != 0 {
                kind |= TO_THE_PC;
            }
            // 6.2.3: what comes too late is not sent again.
            let tries = if kind & 3 == ISOCHRONOUS { 0 } else { TRIES };
            place.write(0, interval << 16 | bursts << 8);
            place.write(4, max_packet << 16 | burst << 8 | kind << 3 | tries << 1);
            place.write(8, way.position);
            place.write(16, expected);
        }
        let removed = closed.map_or(0, |address| 1u32 << endpoint_index(address));
        input.write(0, removed);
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
