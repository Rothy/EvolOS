//! A stream of packets: where each one lies on its way from the device to the
//! driver that borrowed it.

use alloc::{collections::VecDeque, vec::Vec};
use evolos_protocol::{LOST, STREAM_PARTS, UsbEvent};

use crate::descriptor::Flow;

/// Lengths in one message, so that it always fits.
const MAX_LENGTHS: usize = 256;

/// Places for packets in memory that begins at this address. None of them
/// crosses a border of 64 KB.
pub fn places(address: u64, bytes: usize, packet: usize, most: usize) -> Vec<usize> {
    const BORDER: u64 = 1 << 16;
    let mut found = Vec::new();
    let mut place = 0;
    if packet == 0 || packet as u64 > BORDER {
        return found;
    }
    while found.len() < most {
        let start = address + place as u64;
        let border = (start + 1).next_multiple_of(BORDER);
        if start + packet as u64 > border {
            place = (border - address) as usize;
        }
        if place + packet > bytes {
            break;
        }
        found.push(place);
        place += packet;
    }
    found
}

/// xHCI, 6.2.3.6: time between two packets of an isochronous endpoint, as a
/// power of two of 125 µs.
pub fn interval(is_fast: bool, value: u8) -> u32 {
    let value = u32::from(value.clamp(1, 16)) - 1;
    if is_fast { value } else { value + 3 }
}

/// xHCI, 4.11.2.3: how many bursts an isochronous transfer has, and how many
/// packets the last of them. Both without the first one.
pub fn bursts(flow: &Flow) -> (u32, u32) {
    let packets = flow.bytes.div_ceil(flow.endpoint.max_packet.max(1).into());
    let burst = u32::from(flow.endpoint.burst) + 1;
    let last = packets.max(1) - 1;
    (last / burst, last % burst)
}

/// The transfers that the controller has, the oldest first.
#[derive(Default)]
pub struct Queue {
    waiting: VecDeque<(u64, usize)>,
}

impl Queue {
    pub fn push(&mut self, block: u64, buffer: usize) {
        self.waiting.push_back((block, buffer));
    }

    /// The buffer of this transfer, and those of older ones that the
    /// controller left out.
    pub fn finish(&mut self, block: u64) -> Option<(usize, Vec<usize>)> {
        let index = self.waiting.iter().position(|&(it, _)| it == block)?;
        let skipped = self.waiting.drain(..index).map(|(_, it)| it).collect();
        let (_, buffer) = self.waiting.pop_front()?;
        Some((buffer, skipped))
    }
}

/// The memory of the driver. It gets one part after the other and gives each
/// back when it has read it.
pub struct Shelf {
    endpoint: u8,
    /// Bytes in one part, a multiple of eight.
    size: usize,
    is_free: [bool; STREAM_PARTS],
    /// The part that is being filled, and the bytes in it.
    part: usize,
    used: usize,
    lengths: Vec<u16>,
    /// Something is missing at this place of the stream.
    has_gap: bool,
}

impl Shelf {
    pub fn new(endpoint: u8, bytes: usize) -> Shelf {
        Shelf {
            endpoint,
            size: bytes / STREAM_PARTS,
            is_free: [true; STREAM_PARTS],
            part: 0,
            used: 0,
            lengths: Vec::new(),
            has_gap: false,
        }
    }

    /// Where a packet goes, and the message about a part that is full now.
    /// Without a free part, the packet is lost.
    pub fn put(&mut self, length: usize) -> (Option<usize>, Option<UsbEvent>) {
        let is_full = self.used + length > self.size || self.lengths.len() + 2 > MAX_LENGTHS;
        let full = if is_full { self.finish() } else { None };
        if !self.is_free[self.part] || length > self.size {
            self.has_gap = true;
            return (None, full);
        }
        if core::mem::take(&mut self.has_gap) {
            self.lengths.push(LOST);
        }
        let place = self.part * self.size + self.used;
        self.lengths.push(length as u16);
        self.used += length.next_multiple_of(8);
        (Some(place), full)
    }

    /// A packet did not arrive.
    pub fn skip(&mut self) {
        self.has_gap = true;
    }

    /// Hands out what is there early, but only if the driver keeps up. Many
    /// small parts would only cost it time.
    pub fn hurry(&mut self) -> Option<UsbEvent> {
        let free = self.is_free.iter().filter(|&&it| it).count();
        (free > STREAM_PARTS / 2).then(|| self.finish()).flatten()
    }

    /// Hands out what is there, if there is something.
    pub fn finish(&mut self) -> Option<UsbEvent> {
        if self.lengths.is_empty() {
            return None;
        }
        let part = self.part;
        self.is_free[part] = false;
        self.part = (part + 1) % STREAM_PARTS;
        self.used = 0;
        Some(UsbEvent::Packets {
            endpoint: self.endpoint,
            part: part as u8,
            lengths: core::mem::take(&mut self.lengths),
        })
    }

    pub fn free(&mut self, part: u8) {
        if let Some(is_free) = self.is_free.get_mut(usize::from(part)) {
            *is_free = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptor::Endpoint;

    fn packets(part: u8, lengths: &[u16]) -> Option<UsbEvent> {
        Some(UsbEvent::Packets {
            endpoint: 0x81,
            part,
            lengths: lengths.into(),
        })
    }

    #[test]
    fn no_packet_crosses_a_border() {
        assert_eq!(places(0x1_0000, 4096, 1024, 9), [0, 1024, 2048, 3072]);
        assert_eq!(places(0x1_0000, 4096, 1024, 2), [0, 1024]);
        assert_eq!(places(0xF800, 8192, 1500, 9), [0, 2048, 3548, 5048, 6548]);
        for (packet, count) in [(3072, 341), (1024, 1024), (65536, 15), (1, 5000)] {
            let address = 0x7_3000;
            let all = places(address, 1 << 20, packet, 5000);
            let mut end = 0;
            for &place in &all {
                let first = address + place as u64;
                assert!(place >= end && place + packet <= 1 << 20);
                assert_eq!(first >> 16, (first + packet as u64 - 1) >> 16);
                end = place + packet;
            }
            assert!(all.len() >= count * 9 / 10, "{packet}: {}", all.len());
        }
        assert!(places(0, 1 << 20, 0, 9).is_empty());
        assert!(places(0, 1 << 20, 65537, 9).is_empty());
    }

    #[test]
    fn a_later_transfer_ends_the_ones_before() {
        let mut queue = Queue::default();
        for number in 0..5 {
            queue.push(100 + number, number as usize);
        }
        assert_eq!(queue.finish(100), Some((0, vec![])));
        assert_eq!(queue.finish(100), None);
        assert_eq!(queue.finish(103), Some((3, vec![1, 2])));
        assert_eq!(queue.finish(101), None);
        assert_eq!(queue.finish(104), Some((4, vec![])));
        assert_eq!(queue.finish(104), None);
    }

    #[test]
    fn packets_lie_one_after_another() {
        let mut shelf = Shelf::new(0x81, STREAM_PARTS * 104);
        assert_eq!(shelf.finish(), None);
        assert_eq!(shelf.put(60), (Some(0), None));
        assert_eq!(shelf.put(40), (Some(64), None));
        assert_eq!(shelf.put(30), (Some(104), packets(0, &[60, 40])));
        assert_eq!(shelf.finish(), packets(1, &[30]));
        assert_eq!(shelf.finish(), None);
        assert_eq!(shelf.put(0), (Some(208), None));
        assert_eq!(shelf.finish(), packets(2, &[0]));
    }

    #[test]
    fn a_slow_driver_loses_packets_and_knows_it() {
        let mut shelf = Shelf::new(0x81, STREAM_PARTS * 104);
        for part in 0..STREAM_PARTS {
            assert_eq!(shelf.put(100).0, Some(part * 104));
            assert_eq!(shelf.finish(), packets(part as u8, &[100]));
        }
        assert_eq!(shelf.put(1), (None, None));
        shelf.free(1);
        assert_eq!(shelf.put(1), (None, None), "it is not its turn");
        shelf.free(200);
        shelf.free(0);
        assert_eq!(shelf.put(1), (Some(0), None));
        assert_eq!(shelf.put(2), (Some(8), None));
        assert_eq!(shelf.finish(), packets(0, &[LOST, 1, 2]));
        shelf.skip();
        assert_eq!(shelf.finish(), None, "a gap waits for what follows");
        assert_eq!(shelf.put(3), (Some(104), None));
        assert_eq!(shelf.finish(), packets(1, &[LOST, 3]));
    }

    #[test]
    fn every_message_fits() {
        let mut shelf = Shelf::new(0x81, 1 << 20);
        let mut longest = 0;
        for number in 0..4000 {
            shelf.skip();
            if let (_, Some(event)) = shelf.put(500 + number % 20) {
                let UsbEvent::Packets { part, lengths, .. } = &event else {
                    panic!("{event:?}");
                };
                assert!(lengths.len() <= MAX_LENGTHS);
                longest = longest.max(lengths.len());
                shelf.free(*part);
            }
        }
        assert!(longest > MAX_LENGTHS / 2);
        assert_eq!(shelf.put(65537).0, None);
    }

    #[test]
    fn a_driver_that_keeps_up_gets_packets_early() {
        let mut shelf = Shelf::new(0x81, STREAM_PARTS * 104);
        for part in 0..STREAM_PARTS / 2 {
            shelf.put(8);
            assert_eq!(shelf.hurry(), packets(part as u8, &[8]));
        }
        shelf.put(8);
        assert_eq!(shelf.hurry(), None);
        shelf.free(0);
        assert_eq!(shelf.hurry(), packets(8, &[8]));
    }

    #[test]
    fn places_and_lengths_agree() {
        let mut shelf = Shelf::new(0x81, 1 << 20);
        let all: Vec<usize> = [3000, 12, 0, 8, 2047]
            .iter()
            .filter_map(|&length| shelf.put(length).0)
            .collect();
        let Some(UsbEvent::Packets { lengths, .. }) = shelf.finish() else {
            panic!("there is something");
        };
        let found = evolos_protocol::packets(&lengths).flatten();
        assert!(found.map(|it| it.start).eq(all));
    }

    #[test]
    fn transfers_are_described() {
        let count = |max_packet, burst, bytes| {
            bursts(&Flow {
                interface: 1,
                setting: 1,
                address: 0x81,
                is_isochronous: true,
                endpoint: Endpoint {
                    number: 1,
                    max_packet,
                    burst,
                    interval: 1,
                },
                mult: 0,
                bytes,
            })
        };
        assert_eq!(count(1024, 0, 1024), (0, 0));
        assert_eq!(count(1024, 2, 3072), (0, 2));
        assert_eq!(count(800, 2, 2400), (0, 2));
        assert_eq!(count(1024, 1, 3000), (1, 0));
        assert_eq!(count(1024, 15, 49152), (2, 15));
        assert_eq!(count(1024, 15, 0), (0, 0));
        assert_eq!(
            [1, 4, 16, 0, 99].map(|it| interval(true, it)),
            [0, 3, 15, 0, 15]
        );
        assert_eq!([1, 2].map(|it| interval(false, it)), [3, 4]);
    }
}
