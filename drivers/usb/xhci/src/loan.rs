//! What a driver on trial may ask of the device that it has on loan.

use alloc::vec::Vec;
use evolos_protocol::{MAX_TRANSFER, MAX_USB, UsbEndpoint, UsbEvent, UsbProblem, UsbRequest};

use crate::descriptor::Flow;

/// In the address of an endpoint and in the kind of a request.
const TO_THE_PC: u8 = 0x80;

/// A request that is allowed and complete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    Control {
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        data: Vec<u8>,
        length: u16,
    },
    /// The length is that of whole packets.
    Read {
        endpoint: u8,
        length: u16,
    },
    Write {
        endpoint: u8,
        bytes: Vec<u8>,
    },
    Stream(Flow),
    Free {
        part: u8,
    },
    Quiet {
        endpoint: u8,
    },
}

/// Looks at every request before the device gets it.
pub struct Desk {
    endpoints: Vec<UsbEndpoint>,
    flows: Vec<Flow>,
    /// Interfaces that take a new firmware.
    firmware: Vec<u8>,
    busy: Vec<u8>,
    /// The endpoint that sends without an end. It is busy as well.
    streaming: Option<u8>,
    /// Parts of writes that wait for the last one.
    parts: Vec<(u8, Vec<u8>)>,
}

impl Desk {
    pub fn new(endpoints: Vec<UsbEndpoint>, flows: Vec<Flow>, firmware: Vec<u8>) -> Desk {
        Desk {
            endpoints,
            flows,
            firmware,
            busy: Vec::new(),
            streaming: None,
            parts: Vec::new(),
        }
    }

    /// Returns `None` if more parts have to come.
    pub fn accept(&mut self, request: UsbRequest) -> Result<Option<Job>, UsbProblem> {
        match request {
            UsbRequest::Control {
                kind,
                request,
                value,
                index,
                data,
                length,
            } => {
                let reads = kind & TO_THE_PC != 0;
                if data.len() > MAX_USB
                    || usize::from(length) > MAX_TRANSFER
                    || reads && !data.is_empty()
                    || !reads && length != 0
                {
                    return Err(UsbProblem::Wrong);
                }
                if self.is_locked(kind, request, index) {
                    return Err(UsbProblem::Locked);
                }
                Ok(Some(Job::Control {
                    kind,
                    request,
                    value,
                    index,
                    data,
                    length,
                }))
            }
            UsbRequest::Read { endpoint, length } => {
                let size = self.free(endpoint, true)?;
                self.busy.push(endpoint);
                let length = whole_packets(size, length);
                Ok(Some(Job::Read { endpoint, length }))
            }
            UsbRequest::Write {
                endpoint,
                bytes,
                last,
            } => {
                self.free(endpoint, false)?;
                let known = self.parts.iter().position(|(other, _)| *other == endpoint);
                let mut all = known.map_or(Vec::new(), |index| self.parts.swap_remove(index).1);
                if all.len() + bytes.len() > MAX_TRANSFER {
                    return Err(UsbProblem::Wrong);
                }
                all.extend(bytes);
                if !last {
                    self.parts.push((endpoint, all));
                    return Ok(None);
                }
                self.busy.push(endpoint);
                Ok(Some(Job::Write {
                    endpoint,
                    bytes: all,
                }))
            }
            UsbRequest::Stream {
                interface,
                setting,
                endpoint,
            } => {
                let place = (interface, setting, endpoint);
                let mut flows = self.flows.iter();
                let flow = flows.find(|it| (it.interface, it.setting, it.address) == place);
                let is_free = self.streaming.is_none() && !self.busy.contains(&endpoint);
                let flow = *flow.filter(|_| is_free).ok_or(UsbProblem::Wrong)?;
                self.busy.push(endpoint);
                self.streaming = Some(endpoint);
                Ok(Some(Job::Stream(flow)))
            }
            // The stream may have ended meanwhile.
            UsbRequest::Free { endpoint, part } => {
                let is_known = self.streaming == Some(endpoint);
                Ok(is_known.then_some(Job::Free { part }))
            }
            UsbRequest::Quiet { endpoint } => {
                let is_known = self.streaming == Some(endpoint);
                let job = is_known.then_some(Job::Quiet { endpoint });
                job.ok_or(UsbProblem::Wrong).map(Some)
            }
        }
    }

    /// The endpoint takes the next request.
    pub fn finish(&mut self, endpoint: u8) {
        self.busy.retain(|&other| other != endpoint);
        self.streaming.take_if(|other| *other == endpoint);
    }

    fn free(&self, endpoint: u8, reads: bool) -> Result<u16, UsbProblem> {
        let is_right = (endpoint & TO_THE_PC != 0) == reads && !self.busy.contains(&endpoint);
        let known = self.endpoints.iter().find(|it| it.address == endpoint);
        known
            .filter(|_| is_right)
            .map(|it| it.size)
            .ok_or(UsbProblem::Wrong)
    }

    /// USB 2.0, 9.3 and 9.4. Address, configuration and features of a device
    /// belong to the driver of the controller.
    fn is_locked(&self, kind: u8, request: u8, index: u16) -> bool {
        const STANDARD: u8 = 0;
        const CLASS: u8 = 1;
        const VENDOR: u8 = 2;
        const INTERFACE: u8 = 1;
        const ENDPOINT: u8 = 2;
        /// Status, descriptor, configuration and setting of an interface.
        const READING: [u8; 4] = [0, 6, 8, 10];
        let recipient = kind & 0x1F;
        let is_firmware = recipient == INTERFACE && self.firmware.contains(&(index as u8));
        match kind >> 5 & 3 {
            STANDARD => kind & TO_THE_PC == 0 || !READING.contains(&request),
            // Some devices do not look at the recipient.
            CLASS if !self.firmware.is_empty() => {
                is_firmware || !matches!(recipient, INTERFACE | ENDPOINT)
            }
            CLASS | VENDOR => is_firmware,
            _ => true,
        }
    }
}

/// A device that sends more than was asked for would otherwise cause an error.
fn whole_packets(size: u16, length: u16) -> u16 {
    let size = usize::from(size).max(1);
    let most = MAX_TRANSFER / size * size;
    let length = usize::from(length).max(1).next_multiple_of(size);
    length.min(most) as u16
}

/// What arrived, in messages.
pub fn answer(endpoint: u8, bytes: &[u8]) -> Vec<UsbEvent> {
    let (parts, rest) = bytes.split_at(bytes.len().saturating_sub(1) / MAX_USB * MAX_USB);
    let parts = parts.chunks(MAX_USB).map(|part| UsbEvent::Part {
        endpoint,
        bytes: part.into(),
    });
    let done = UsbEvent::Done {
        endpoint,
        bytes: rest.into(),
    };
    parts.chain([done]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptor::Endpoint;
    use evolos_protocol::UsbKind;

    fn desk(firmware: &[u8]) -> Desk {
        let endpoints = [(0x81, 64), (0x02, 512), (0x83, 20)].map(|(address, size)| UsbEndpoint {
            address,
            kind: UsbKind::Bulk,
            size,
            interface: 0,
        });
        let flow = |setting, address, is_isochronous| Flow {
            interface: 1,
            setting,
            address,
            is_isochronous,
            endpoint: Endpoint::default(),
            mult: 0,
            bytes: 100,
        };
        let flows = vec![
            flow(0, 0x81, false),
            flow(1, 0x85, true),
            flow(2, 0x85, true),
        ];
        Desk::new(endpoints.into(), flows, firmware.into())
    }

    fn stream(interface: u8, setting: u8, endpoint: u8) -> UsbRequest {
        UsbRequest::Stream {
            interface,
            setting,
            endpoint,
        }
    }

    #[test]
    fn one_stream_flows_until_it_is_quiet() {
        let mut desk = desk(&[]);
        let quiet = |endpoint| UsbRequest::Quiet { endpoint };
        let free = |endpoint| UsbRequest::Free { endpoint, part: 3 };
        for (interface, setting, endpoint) in [(1, 0, 0x85), (0, 1, 0x85), (1, 3, 0x85), (1, 1, 5)]
        {
            let result = desk.accept(stream(interface, setting, endpoint));
            assert_eq!(result, Err(UsbProblem::Wrong));
        }
        assert_eq!(desk.accept(quiet(0x85)), Err(UsbProblem::Wrong));
        let Ok(Some(Job::Stream(flow))) = desk.accept(stream(1, 2, 0x85)) else {
            panic!("a setting that the device has");
        };
        assert_eq!((flow.setting, flow.address), (2, 0x85));
        assert_eq!(desk.accept(stream(1, 1, 0x85)), Err(UsbProblem::Wrong));
        assert_eq!(desk.accept(stream(1, 0, 0x81)), Err(UsbProblem::Wrong));
        assert_eq!(desk.accept(free(0x85)), Ok(Some(Job::Free { part: 3 })));
        assert_eq!(desk.accept(free(0x81)), Ok(None));
        assert_eq!(desk.accept(quiet(0x81)), Err(UsbProblem::Wrong));
        let job = Job::Quiet { endpoint: 0x85 };
        assert_eq!(desk.accept(quiet(0x85)), Ok(Some(job)));
        desk.finish(0x85);
        assert_eq!(desk.accept(free(0x85)), Ok(None));
        assert!(desk.accept(stream(1, 1, 0x85)).is_ok());
    }

    #[test]
    fn an_endpoint_streams_or_answers() {
        let mut desk = desk(&[]);
        let read = || UsbRequest::Read {
            endpoint: 0x81,
            length: 8,
        };
        assert!(desk.accept(read()).is_ok());
        assert_eq!(desk.accept(stream(1, 0, 0x81)), Err(UsbProblem::Wrong));
        desk.finish(0x81);
        assert!(desk.accept(stream(1, 0, 0x81)).is_ok());
        assert_eq!(desk.accept(read()), Err(UsbProblem::Wrong));
        desk.finish(0x81);
        assert!(desk.accept(read()).is_ok());
    }

    fn is_locked(desk: &mut Desk, kind: u8, request: u8, index: u16) -> bool {
        let request = UsbRequest::Control {
            kind,
            request,
            value: 1,
            index,
            data: vec![],
            length: 0,
        };
        match desk.accept(request) {
            Ok(Some(Job::Control { .. })) => false,
            Err(UsbProblem::Locked) => true,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn standard_requests_only_read() {
        let mut desk = desk(&[]);
        for (kind, request) in [(0x80, 0), (0x80, 6), (0x81, 6), (0x80, 8), (0x81, 10)] {
            assert!(!is_locked(&mut desk, kind, request, 0), "{kind} {request}");
        }
        for request in 0..=255 {
            for kind in 0..=2 {
                assert!(is_locked(&mut desk, kind, request, 0), "{kind} {request}");
            }
        }
        // These write, whatever the direction says.
        for request in [1, 3, 5, 7, 9, 11, 48, 49] {
            assert!(is_locked(&mut desk, 0x80, request, 0), "{request}");
        }
        for kind in [0x60, 0xE0] {
            assert!(is_locked(&mut desk, kind, 0, 0), "there is no such kind");
        }
    }

    #[test]
    fn requests_of_a_class_and_a_manufacturer_pass() {
        let mut desk = desk(&[]);
        for kind in [0x20, 0x21, 0x22, 0xA0, 0xA1, 0x40, 0x41, 0x42, 0xC0, 0xC1] {
            assert!(!is_locked(&mut desk, kind, 1, 0), "{kind}");
        }
    }

    #[test]
    fn nothing_reaches_the_interface_for_firmware() {
        let mut desk = desk(&[2]);
        for (kind, index, locked) in [
            (0x21, 2, true),
            (0x21, 0x0102, true),
            (0xA1, 2, true),
            (0x41, 2, true),
            (0x20, 0, true),
            (0x23, 0, true),
            (0x21, 1, false),
            (0x22, 2, false),
            (0x40, 2, false),
            (0x41, 0, false),
        ] {
            let result = is_locked(&mut desk, kind, 1, index);
            assert_eq!(result, locked, "{kind} {index}");
        }
    }

    #[test]
    fn a_request_has_to_fit_its_direction() {
        let mut desk = desk(&[]);
        for (kind, data, length) in [
            (0xC0, vec![1], 1),
            (0x40, vec![], 1),
            (0x40, vec![0; MAX_USB + 1], 0),
            (0xC0, vec![], MAX_TRANSFER as u16 + 1),
        ] {
            let request = UsbRequest::Control {
                kind,
                request: 1,
                value: 0,
                index: 0,
                data,
                length,
            };
            assert_eq!(desk.accept(request), Err(UsbProblem::Wrong));
        }
    }

    #[test]
    fn reads_take_whole_packets() {
        for (size, length, expected) in [
            (64, 1, 64),
            (64, 64, 64),
            (64, 65, 128),
            (64, 4096, 4096),
            (64, u16::MAX, 4096),
            (20, 8, 20),
            (20, 4096, 4080),
            (1024, 0, 1024),
            (0, 9, 9),
        ] {
            assert_eq!(whole_packets(size, length), expected, "{size} {length}");
        }
    }

    #[test]
    fn an_endpoint_does_one_thing_at_a_time() {
        let mut desk = desk(&[]);
        let read = |endpoint| UsbRequest::Read {
            endpoint,
            length: 8,
        };
        let job = |endpoint, length| Ok(Some(Job::Read { endpoint, length }));
        assert_eq!(desk.accept(read(0x81)), job(0x81, 64));
        assert_eq!(desk.accept(read(0x81)), Err(UsbProblem::Wrong));
        assert_eq!(desk.accept(read(0x83)), job(0x83, 20));
        desk.finish(0x81);
        assert_eq!(desk.accept(read(0x81)), job(0x81, 64));
        for endpoint in [0, 0x02, 0x82, 0xFF] {
            assert_eq!(desk.accept(read(endpoint)), Err(UsbProblem::Wrong));
        }
    }

    #[test]
    fn a_write_waits_for_its_last_part() {
        let mut desk = desk(&[]);
        let write = |endpoint, bytes: &[u8], last| UsbRequest::Write {
            endpoint,
            bytes: bytes.into(),
            last,
        };
        let job = |bytes| Ok(Some(Job::Write { endpoint: 2, bytes }));
        assert_eq!(desk.accept(write(2, &[1, 2], false)), Ok(None));
        assert_eq!(desk.accept(write(2, &[3], false)), Ok(None));
        assert_eq!(desk.accept(write(2, &[4], true)), job(vec![1, 2, 3, 4]));
        assert_eq!(desk.accept(write(2, &[5], true)), Err(UsbProblem::Wrong));
        desk.finish(2);
        assert_eq!(desk.accept(write(0x81, &[1], true)), Err(UsbProblem::Wrong));

        for _ in 0..MAX_TRANSFER / 1024 {
            assert_eq!(desk.accept(write(2, &[0; 1024], false)), Ok(None));
        }
        assert_eq!(desk.accept(write(2, &[1], false)), Err(UsbProblem::Wrong));
        assert_eq!(desk.accept(write(2, &[], true)), job(vec![]));
    }

    #[test]
    fn long_answers_go_in_parts() {
        let done = |bytes: Vec<u8>| UsbEvent::Done { endpoint: 1, bytes };
        assert_eq!(answer(1, &[]), [done(vec![])]);
        assert_eq!(answer(1, &[7; MAX_USB]), [done(vec![7; MAX_USB])]);
        let part = UsbEvent::Part {
            endpoint: 1,
            bytes: vec![7; MAX_USB],
        };
        assert_eq!(answer(1, &[7; MAX_USB + 2]), [part, done(vec![7, 7])]);
    }
}
