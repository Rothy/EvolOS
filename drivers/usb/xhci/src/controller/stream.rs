//! Streams: what a device on loan sends without an end, like the pictures of a
//! camera.

use alloc::vec::Vec;
use evolos_cell::{
    DeviceMemory, Handle, Memory, Registers, Shared, Word,
    api::{Error, Rights},
    log,
};
use evolos_protocol::{STREAM_MEMORY, STREAM_PACKET, UsbEvent, UsbProblem};
use evolos_usb::{
    descriptor::Flow,
    stream::{Queue, Shelf, bursts, places},
};

use super::{
    Controller, DONE, ENDPOINT_STOPPED, Events, Fault, REPORT_WHEN_DONE, REPORT_WHEN_SHORT, SHORT,
    STALLED,
    context::{Way, WayKind, endpoint_index},
    kind, request, transfer,
};
use crate::{
    links::Links,
    ring::{Block, PAGE, Ring},
};

const SET_INTERFACE: u8 = 11;
/// 6.4.5: no resources, no bandwidth, and no bandwidth at a second bus.
const CROWDED: [u8; 3] = [7, 8, 35];
/// More would be gone before the driver looks again.
const MOST_AT_ONCE: u32 = 16 << 10;
/// Each of them causes an event, and other devices need places for theirs.
const TRANSFERS: usize = Events::BLOCKS * 3 / 4;

/// It stays mapped, so it is used again.
pub struct StreamMemory {
    /// A page with the ring, then what the controller writes.
    shared: Shared,
    /// What the driver reads.
    target: Registers<'static>,
    handle: Handle,
}

impl StreamMemory {
    fn new(dma: &Handle) -> Result<StreamMemory, Error> {
        let handle = Handle::memory(STREAM_MEMORY as u64)?;
        Ok(StreamMemory {
            shared: Shared::new(dma, 1 + STREAM_MEMORY / PAGE)?,
            target: Registers::map(&handle)?,
            handle,
        })
    }

    /// The next driver must not see what this one got.
    fn clear(&self) {
        self.shared.clear(PAGE + STREAM_MEMORY);
        for offset in (0..STREAM_MEMORY).step_by(8) {
            self.target.write(offset, 0u64);
        }
    }
}

pub struct Stream {
    flow: Flow,
    ring: Ring,
    queue: Queue,
    /// Longest packet, and where each transfer puts its own.
    length: u32,
    places: Vec<usize>,
    data: Shared,
    shelf: Shelf,
    /// The controller has to hear of new transfers.
    is_new: bool,
    /// How the stream ended.
    fault: Option<u8>,
    memory: StreamMemory,
}

impl Stream {
    fn new(flow: Flow, memory: StreamMemory) -> Stream {
        let data = memory.shared.page(1);
        let length = if flow.is_isochronous {
            flow.bytes
        } else {
            STREAM_PACKET as u32
        };
        let places = places(data.bus(), STREAM_MEMORY, length as usize, TRANSFERS);
        let mut stream = Stream {
            flow,
            ring: Ring::with_page(memory.shared.page(0)),
            queue: Queue::default(),
            length,
            places,
            data,
            shelf: Shelf::new(flow.address, STREAM_MEMORY),
            is_new: false,
            fault: None,
            memory,
        };
        for buffer in 0..stream.places.len() {
            stream.ask(buffer);
        }
        // Not before the endpoint is ready.
        stream.is_new = false;
        stream
    }

    pub fn index(&self) -> u32 {
        endpoint_index(self.flow.address)
    }

    pub fn ring(&self) -> &Ring {
        &self.ring
    }

    pub fn free(&mut self, part: u8) {
        self.shelf.free(part);
    }

    fn ask(&mut self, buffer: usize) {
        /// 6.4.1.3: as soon as possible instead of at a certain time.
        const NOW: u32 = 1 << 31;
        let mut flags = REPORT_WHEN_DONE | REPORT_WHEN_SHORT;
        let mut kind = kind::NORMAL;
        if self.flow.is_isochronous {
            let (count, last) = bursts(&self.flow);
            flags |= NOW | count << 7 | last << 16;
            kind = kind::ISOCHRONOUS;
        }
        let address = self.data.at(self.places[buffer]).bus();
        let block = Block::new(kind, address, self.length, flags);
        self.queue.push(self.ring.push(block), buffer);
        self.is_new = true;
    }

    /// Returns a message about packets that are complete.
    pub fn report(&mut self, code: u8, event: Block) -> Option<UsbEvent> {
        if ENDPOINT_STOPPED.contains(&code) {
            return None;
        }
        let Some((buffer, skipped)) = self.queue.finish(event.parameter) else {
            // 4.10.3: the controller had nothing to do, or it missed a time.
            self.is_new = true;
            return None;
        };
        let is_fine = code == DONE || code == SHORT;
        if !self.flow.is_isochronous && !is_fine {
            self.fault = Some(code);
            return None;
        }
        for buffer in skipped {
            self.shelf.skip();
            self.ask(buffer);
        }
        let mut full = None;
        if is_fine {
            let left = event.status & 0xFF_FFFF;
            let length = self.length.saturating_sub(left) as usize;
            // Cameras send empty packets all the time.
            if length > 0 || !self.flow.is_isochronous {
                let (place, event) = self.shelf.put(length);
                full = event;
                if let Some(place) = place {
                    let from = self.data.at(self.places[buffer]);
                    transfer(&from, &Part(self.memory.target, place), length);
                }
            }
        } else {
            self.shelf.skip();
        }
        self.ask(buffer);
        full
    }
}

/// The memory of the driver from this place on.
struct Part(Registers<'static>, usize);

impl Memory for Part {
    fn read<T: Word>(&self, offset: usize) -> T {
        self.0.read(self.1 + offset)
    }

    fn write<T: Word>(&self, offset: usize, value: T) {
        self.0.write(self.1 + offset, value);
    }
}

impl Controller {
    /// Hands out what arrived and lets the controller go on.
    pub(super) fn go_on_streaming(&mut self, driver: &mut Links) {
        let mut ready = Vec::new();
        for (&slot, device) in &mut self.devices {
            let Some(loan) = &mut device.loan else {
                continue;
            };
            let Some(stream) = &mut loan.stream else {
                continue;
            };
            if let Some(event) = stream.shelf.hurry() {
                driver.tell_driver(loan.connection, &event);
            }
            if core::mem::take(&mut stream.is_new) {
                ready.push((slot, stream.index()));
            }
        }
        for (slot, endpoint) in ready {
            self.ring_doorbell(slot, endpoint);
        }
    }

    /// The desk has checked that no other stream of this device flows.
    pub(super) fn start_stream(
        &mut self,
        driver: &mut Links,
        dma: &Handle,
        slot: u8,
        flow: Flow,
    ) -> Result<(), UsbProblem> {
        let mut loans = self.devices.values().filter_map(|it| it.loan.as_ref());
        let is_too_much = flow.is_isochronous && flow.bytes > MOST_AT_ONCE;
        if is_too_much || loans.any(|loan| loan.stream.is_some()) {
            return Err(UsbProblem::Crowded);
        }
        let loan = self.loan(slot).ok_or(UsbProblem::Failed)?;
        let is_open = loan.pipes().any(|pipe| pipe.address == flow.address);
        if is_open == flow.is_isochronous {
            return Err(UsbProblem::Wrong);
        }
        if loan.stuck.is_some() {
            return Err(UsbProblem::Failed);
        }
        let memory = match self.streaming.take() {
            Some(memory) => memory,
            None => StreamMemory::new(dma).map_err(|_| UsbProblem::Crowded)?,
        };
        let handle = memory.handle.duplicate(Rights::ALL).ok();
        let stream = Stream::new(flow, memory);
        let result = if flow.is_isochronous {
            self.open_stream(driver, slot, stream)
        } else {
            self.turn_to_stream(driver, slot, stream)
        };
        if let Err(fault) = result {
            log!("no stream: {fault:?}");
            self.end_stream(driver, slot);
            return Err(match fault {
                Fault::Refused => UsbProblem::Refused,
                Fault::Code(code) if CROWDED.contains(&code) => UsbProblem::Crowded,
                _ => UsbProblem::Failed,
            });
        }
        let loan = self.loan(slot).ok_or(UsbProblem::Failed)?;
        let handle = handle.filter(|_| !core::mem::replace(&mut loan.has_memory, true));
        if let Some(stream) = &mut loan.stream {
            stream.is_new = true;
        }
        let endpoint = flow.address;
        driver.give_driver(loan.connection, &UsbEvent::Stream { endpoint }, handle);
        log!("a stream with up to {} bytes at once", flow.bytes);
        self.go_on_streaming(driver);
        Ok(())
    }

    /// 4.6.6: the bus keeps time free for the endpoint from here on.
    fn open_stream(&mut self, driver: &mut Links, slot: u8, stream: Stream) -> Result<(), Fault> {
        let flow = stream.flow;
        let way = Way {
            address: flow.address,
            kind: WayKind::Isochronous {
                mult: flow.mult,
                bytes: flow.bytes,
            },
            endpoint: flow.endpoint,
            // `Stream::new` has filled the ring already.
            position: Ring::new(stream.memory.shared.page(0)).position(),
        };
        if let Err(fault) = self.configure(driver, slot, &[way], None) {
            // The controller does not know the memory then.
            stream.memory.clear();
            self.streaming = Some(stream.memory);
            return Err(fault);
        }
        self.loan(slot).ok_or(Fault::Nonsense)?.stream = Some(stream);
        self.set_interface(driver, slot, flow.interface, flow.setting)
    }

    /// The endpoint is open already and gets other transfers.
    fn turn_to_stream(
        &mut self,
        driver: &mut Links,
        slot: u8,
        stream: Stream,
    ) -> Result<(), Fault> {
        let endpoint = stream.index();
        let position = Ring::new(stream.memory.shared.page(0)).position();
        self.loan(slot).ok_or(Fault::Nonsense)?.stream = Some(stream);
        // It may stand still already.
        let _ = self.stop_endpoint(driver, slot, endpoint);
        self.command(driver, kind::SET_POSITION, slot, position, endpoint << 16)?;
        Ok(())
    }

    /// 4.6.8: the counting of packets begins anew, as it does in the device.
    fn open_again(&mut self, driver: &mut Links, slot: u8, flow: Flow) -> Result<(), Fault> {
        let device = self.devices.get(&slot).ok_or(Fault::Nonsense)?;
        let ring = device.ring(endpoint_index(flow.address));
        let way = Way {
            address: flow.address,
            kind: WayKind::Bulk,
            endpoint: flow.endpoint,
            position: ring.ok_or(Fault::Nonsense)?.position(),
        };
        self.configure(driver, slot, &[way], Some(flow.address))
    }

    fn stop_endpoint(&mut self, driver: &mut Links, slot: u8, endpoint: u32) -> Result<(), Fault> {
        self.command(driver, kind::STOP_ENDPOINT, slot, 0, endpoint << 16)?;
        Ok(())
    }

    fn set_interface(
        &mut self,
        driver: &mut Links,
        slot: u8,
        interface: u8,
        setting: u8,
    ) -> Result<(), Fault> {
        let choice = request(0x01, SET_INTERFACE, setting.into(), interface.into(), 0);
        self.control(driver, slot, choice)
    }

    /// Without an open stream, nothing happens.
    pub(super) fn end_stream(&mut self, driver: &mut Links, slot: u8) {
        // From here on its events count no more.
        let Some(stream) = self.loan(slot).and_then(|loan| loan.stream.take()) else {
            return;
        };
        let flow = stream.flow;
        let endpoint = stream.index();
        let result = if flow.is_isochronous {
            let _ = self.stop_endpoint(driver, slot, endpoint);
            let result = self.configure(driver, slot, &[], Some(flow.address));
            // This also turns off the light of a camera.
            let _ = self.set_interface(driver, slot, flow.interface, 0);
            result
        } else if stream.fault.is_some() {
            self.clear_halt(driver, slot, flow.address)
        } else {
            let _ = self.stop_endpoint(driver, slot, endpoint);
            let result = self.open_again(driver, slot, flow);
            // No standard says how such a camera hears of the end. This is usual.
            let _ = self.clear_feature(driver, slot, flow.address);
            result
        };
        stream.memory.clear();
        if let Some(loan) = self.loan(slot) {
            loan.desk.finish(flow.address);
            if result.is_err() {
                // The controller may still write to it.
                loan.stuck = Some(stream.memory);
                return;
            }
        }
        self.streaming = Some(stream.memory);
    }

    /// Ends a stream that failed.
    pub(super) fn mend_stream(&mut self, driver: &mut Links, slot: u8) {
        let Some(loan) = self.loan(slot) else {
            return;
        };
        let stream = loan.stream.as_ref();
        let Some((endpoint, code)) = stream.and_then(|it| Some((it.flow.address, it.fault?)))
        else {
            return;
        };
        let connection = loan.connection;
        self.end_stream(driver, slot);
        let problem = if code == STALLED {
            UsbProblem::Refused
        } else {
            UsbProblem::Failed
        };
        driver.tell_driver(connection, &UsbEvent::Failed { endpoint, problem });
    }
}
