//! Lends devices to drivers that are programs, each in a cell of its own.

use alloc::vec::Vec;
use evolos_cell::{DeviceMemory, Handle, Shared, log};
use evolos_protocol::{MAX_ENDPOINTS, MAX_TRANSFER, ROUND, UsbEvent, UsbKind, UsbProblem};
use evolos_usb::{
    descriptor::{Class, Open},
    loan::{Desk, Job, answer},
};

use super::{
    BUFFER, Controller, DONE, ENDPOINT_STOPPED, Fault, Pipe, Port, REPORT_WHEN_DONE,
    REPORT_WHEN_SHORT, SET_CONFIGURATION, SHORT, STALLED, TO_THE_PC, TRIES,
    context::{Way, WayKind},
    copy, kind, request,
    serial::Order,
    store,
    stream::{Stream, StreamMemory},
};
use crate::{
    links::Links,
    ring::{Block, PAGE, Ring},
};

/// One page with the rings and one for the data of each endpoint.
pub const PAGES: usize = 1 + MAX_ENDPOINTS;
const RING: usize = Ring::BYTES.next_multiple_of(64);
const _: () = assert!(MAX_ENDPOINTS * RING <= PAGE && MAX_TRANSFER <= PAGE);

pub struct Loan {
    pub connection: u32,
    /// The rings and the data.
    pub memory: Shared,
    pub desk: Desk,
    pipes: Vec<Lent>,
    pub stream: Option<Stream>,
    /// The driver has the memory for streams.
    pub has_memory: bool,
    /// Memory of a stream that did not stop.
    pub stuck: Option<StreamMemory>,
}

struct Lent {
    pipe: Pipe,
    data: Shared,
    /// Length of the transfer at work.
    length: u32,
    /// How the last transfer failed, until the endpoint works again.
    fault: Option<u8>,
}

impl Loan {
    pub fn pipes(&self) -> impl Iterator<Item = &Pipe> {
        self.pipes.iter().map(|lent| &lent.pipe)
    }

    /// Hands on what a transfer brought.
    pub fn report(&mut self, driver: &mut Links, endpoint: u32, code: u8, event: Block) {
        if let Some(stream) = self.stream.as_mut().filter(|it| it.index() == endpoint) {
            if let Some(event) = stream.report(code, event) {
                driver.tell_driver(self.connection, &event);
            }
            return;
        }
        let mut pipes = self.pipes.iter_mut();
        let Some(lent) = pipes.find(|lent| lent.pipe.index() == endpoint) else {
            return;
        };
        if ENDPOINT_STOPPED.contains(&code) {
            return;
        }
        if code != DONE && code != SHORT {
            lent.fault = Some(code);
            return;
        }
        // Of a stream that just ended.
        if lent.pipe.ring.index(event.parameter).is_none() {
            return;
        }
        let address = lent.pipe.address;
        let left = event.status & 0xFF_FFFF;
        let bytes = if address & TO_THE_PC != 0 {
            copy(&lent.data, lent.length.saturating_sub(left) as usize)
        } else {
            Vec::new()
        };
        self.desk.finish(address);
        for event in answer(address, &bytes) {
            driver.tell_driver(self.connection, &event);
        }
    }
}

impl Controller {
    /// Gives the device at this place to the connection that waits for it.
    /// Returns `false` if there is no such device without a use here.
    pub fn lend_device(
        &mut self,
        driver: &mut Links,
        dma: &Handle,
        connection: u32,
        place: &[u8],
    ) -> bool {
        let mut ports = self.ignored.iter().copied();
        let Some(port) = ports.find(|&port| self.path(port) == place) else {
            return false;
        };
        for _ in 0..TRIES {
            match self.try_to_lend(driver, dma, connection, port) {
                Ok(()) => {
                    log!("{port:?}: on loan to a driver");
                    return true;
                }
                Err(fault) => log!("{port:?}: not on loan: {fault:?}"),
            }
        }
        false
    }

    fn try_to_lend(
        &mut self,
        driver: &mut Links,
        dma: &Handle,
        connection: u32,
        port: Port,
    ) -> Result<(), Fault> {
        let memory = match self.lending.pop() {
            Some(memory) => memory,
            None => Shared::new(dma, PAGES).map_err(|_| Fault::NoRoom)?,
        };
        let slot = match self.open_slot(driver, port) {
            Ok(slot) => slot,
            Err(fault) => {
                self.lending.push(memory);
                return Err(fault);
            }
        };
        let loan = Loan {
            connection,
            memory,
            desk: Desk::new(Vec::new(), Vec::new(), Vec::new()),
            pipes: Vec::new(),
            stream: None,
            has_memory: false,
            stuck: None,
        };
        let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
        device.loan = Some(loan);
        let result = self.prepare_loan(driver, slot);
        if result.is_err() {
            self.remove(driver, slot);
        }
        result
    }

    fn prepare_loan(&mut self, driver: &mut Links, slot: u8) -> Result<(), Fault> {
        let (identity, configuration) = self.identify(driver, slot)?;
        let place = self.path(self.devices[&slot].place.port);
        // The person agreed for the device that was there before.
        let is_known = driver.attached(&place).is_some_and(|known| {
            (known.vendor, known.product) == (identity.vendor, identity.product)
        });
        let mut interfaces = configuration.interfaces.iter();
        // Everything behind a hub would belong to its driver.
        if !is_known || interfaces.any(|it| it.class == Class::Hub) {
            return Err(Fault::Nonsense);
        }
        let memory = self.loan(slot).ok_or(Fault::Nonsense)?.memory;
        memory.clear(PAGE);
        let ways: Vec<Way> = (0..)
            .zip(&configuration.endpoints)
            .map(|(number, open)| Way {
                address: open.about().address,
                kind: match open.kind {
                    UsbKind::Interrupt => WayKind::Interrupt,
                    UsbKind::Bulk => WayKind::Bulk,
                },
                endpoint: open.endpoint,
                position: Ring::new(memory.at(number * RING)).position(),
            })
            .collect();
        self.configure(driver, slot, &ways, None)?;
        let value = configuration.value.into();
        self.control(driver, slot, request(0, SET_CONFIGURATION, value, 0, 0))?;
        let endpoints: Vec<_> = configuration.endpoints.iter().map(Open::about).collect();
        let pipes = (0..)
            .zip(&ways)
            .map(|(number, way)| Lent {
                pipe: Pipe {
                    address: way.address,
                    ring: Ring::new(memory.at(number * RING)),
                },
                data: memory.page(1 + number),
                length: 0,
                fault: None,
            })
            .collect();
        let loan = self.loan(slot).ok_or(Fault::Nonsense)?;
        loan.pipes = pipes;
        loan.desk = Desk::new(
            endpoints.clone(),
            configuration.flows,
            configuration.firmware,
        );
        driver.tell_driver(loan.connection, &UsbEvent::Device { endpoints });
        Ok(())
    }

    /// The connections of the drivers that have a device here.
    pub fn loans(&self) -> impl Iterator<Item = u32> {
        let loans = self.devices.values().filter_map(|it| it.loan.as_ref());
        loans.map(|loan| loan.connection)
    }

    fn lent_slots(&self) -> Vec<u8> {
        let lent = self.devices.iter().filter(|(_, it)| it.loan.is_some());
        lent.map(|(&slot, _)| slot).collect()
    }

    /// Takes the device at this place back, whatever its driver is doing.
    pub fn end_loan(&mut self, driver: &mut Links, place: &[u8]) {
        for slot in self.lent_slots() {
            if self.path(self.devices[&slot].place.port) == place {
                self.remove(driver, slot);
            }
        }
    }

    /// Does what the drivers asked for.
    pub fn serve_loans(&mut self, driver: &mut Links, dma: &Handle) {
        for slot in self.lent_slots() {
            self.serve_loan(driver, dma, slot);
        }
    }

    fn serve_loan(&mut self, driver: &mut Links, dma: &Handle, slot: u8) {
        self.mend_loan(driver, slot);
        self.mend_stream(driver, slot);
        for _ in 0..ROUND {
            let Some(connection) = self.loan(slot).map(|loan| loan.connection) else {
                return;
            };
            if !driver.has_driver(connection) {
                log!("the driver of a device on loan is gone");
                return self.remove(driver, slot);
            }
            let Some(request) = driver.next_for_device(connection) else {
                return;
            };
            let endpoint = request.endpoint();
            let accepted = self.loan(slot).map(|loan| loan.desk.accept(request));
            let result = match accepted {
                Some(Ok(Some(Job::Stream(flow)))) => {
                    let result = self.start_stream(driver, dma, slot, flow);
                    if let (Err(_), Some(loan)) = (result, self.loan(slot)) {
                        loan.desk.finish(endpoint);
                    }
                    result
                }
                Some(Ok(Some(job))) => self.work(driver, slot, connection, job),
                Some(Err(problem)) => Err(problem),
                Some(Ok(None)) | None => Ok(()),
            };
            if let Err(problem) = result {
                driver.tell_driver(connection, &UsbEvent::Failed { endpoint, problem });
            }
        }
    }

    pub(super) fn loan(&mut self, slot: u8) -> Option<&mut Loan> {
        self.devices.get_mut(&slot)?.loan.as_mut()
    }

    /// Endpoints stand still after an error until this.
    fn mend_loan(&mut self, driver: &mut Links, slot: u8) {
        let faults: Vec<(u8, u8)> = self
            .loan(slot)
            .into_iter()
            .flat_map(|loan| &mut loan.pipes)
            .filter_map(|lent| Some((lent.pipe.address, lent.fault.take()?)))
            .collect();
        for (endpoint, code) in faults {
            if self.clear_halt(driver, slot, endpoint).is_err() {
                log!("a device on loan does not recover");
                return self.remove(driver, slot);
            }
            let Some(loan) = self.loan(slot) else {
                return;
            };
            loan.desk.finish(endpoint);
            let connection = loan.connection;
            let problem = if code == STALLED {
                UsbProblem::Refused
            } else {
                UsbProblem::Failed
            };
            driver.tell_driver(connection, &UsbEvent::Failed { endpoint, problem });
        }
    }

    fn work(
        &mut self,
        driver: &mut Links,
        slot: u8,
        connection: u32,
        job: Job,
    ) -> Result<(), UsbProblem> {
        let (address, length, bytes) = match job {
            Job::Control {
                kind,
                request,
                value,
                index,
                data,
                length,
            } => {
                let order = Order {
                    kind,
                    request,
                    value,
                    index,
                    data,
                };
                let bytes = self.ask_lent(driver, slot, &order, length)?;
                for event in answer(0, &bytes) {
                    driver.tell_driver(connection, &event);
                }
                return Ok(());
            }
            Job::Read { endpoint, length } => (endpoint, length.into(), Vec::new()),
            Job::Write { endpoint, bytes } => (endpoint, bytes.len() as u32, bytes),
            Job::Free { part } => {
                if let Some(stream) = self.loan(slot).and_then(|loan| loan.stream.as_mut()) {
                    stream.free(part);
                }
                return Ok(());
            }
            Job::Quiet { endpoint } => {
                self.end_stream(driver, slot);
                let bytes = Vec::new();
                driver.tell_driver(connection, &UsbEvent::Done { endpoint, bytes });
                return Ok(());
            }
            // `start_stream` does it.
            Job::Stream(_) => return Err(UsbProblem::Wrong),
        };
        let loan = self.loan(slot).ok_or(UsbProblem::Failed)?;
        let mut pipes = loan.pipes.iter_mut();
        let lent = pipes
            .find(|lent| lent.pipe.address == address)
            .ok_or(UsbProblem::Wrong)?;
        store(&lent.data, &bytes);
        lent.length = length;
        let flags = REPORT_WHEN_DONE | REPORT_WHEN_SHORT;
        let block = Block::new(kind::NORMAL, lent.data.bus(), length, flags);
        lent.pipe.ring.push(block);
        let endpoint = lent.pipe.index();
        self.ring_doorbell(slot, endpoint);
        Ok(())
    }

    fn ask_lent(
        &mut self,
        driver: &mut Links,
        slot: u8,
        order: &Order,
        length: u16,
    ) -> Result<Vec<u8>, UsbProblem> {
        let given = order.data.len() as u16;
        let request = request(
            order.kind,
            order.request,
            order.value,
            order.index,
            length.max(given),
        );
        match self.control_with(driver, slot, request, &order.data) {
            Ok(moved) if length > 0 => Ok(copy(&self.slot_page(slot, BUFFER), moved.into())),
            Ok(_) => Ok(Vec::new()),
            Err(Fault::Refused) => Err(UsbProblem::Refused),
            Err(_) => Err(UsbProblem::Failed),
        }
    }
}
