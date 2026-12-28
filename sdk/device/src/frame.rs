//! One message on its way: version, number and content.
//!
//! Over a cable, a checksum follows, and COBS encodes all of it so that a zero
//! byte appears only at the borders. Whatever else is on the same cable, such
//! as the messages of a starting chip, is dropped. An encrypted connection
//! does this itself, so there [`pack`] and [`unpack`] are enough.

use serde::{Serialize, de::DeserializeOwned};

use crate::{Refusal, Reply, Request, VERSION};

const HEAD: usize = 3;
const SUM: usize = 4;

/// The longest message before encoding. A full description needs less.
const MAX_PLAIN: usize = 600;
/// The longest message without the parts for the cable.
pub const MAX_PACKED: usize = MAX_PLAIN - SUM;
/// The longest frame, with a zero byte at both ends.
pub const MAX_FRAME: usize = cobs::max_encoding_length(MAX_PLAIN) + 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame<T> {
    pub version: u8,
    /// The answer carries the number of its request.
    pub number: u16,
    /// `None` if this version cannot read it.
    pub content: Option<T>,
}

/// Returns the bytes for an encrypted connection. `None` means that the message
/// is too long.
pub fn pack<'a>(
    number: u16,
    content: &impl Serialize,
    buffer: &'a mut [u8; MAX_PACKED],
) -> Option<&'a [u8]> {
    buffer[0] = VERSION;
    buffer[1..HEAD].copy_from_slice(&number.to_le_bytes());
    let used = postcard::to_slice(content, &mut buffer[HEAD..]).ok()?.len();
    Some(&buffer[..HEAD + used])
}

pub fn unpack<T: DeserializeOwned>(packed: &[u8]) -> Option<Frame<T>> {
    let (&[version, low, high], content) = packed.split_first_chunk::<HEAD>()?;
    let content = match postcard::take_from_bytes(content) {
        Ok((content, [])) if version == VERSION => Some(content),
        _ => None,
    };
    Some(Frame {
        version,
        number: u16::from_le_bytes([low, high]),
        content,
    })
}

/// Returns the bytes for a cable. `None` means that the message is too long.
pub fn write<'a>(
    number: u16,
    content: &impl Serialize,
    buffer: &'a mut [u8; MAX_FRAME],
) -> Option<&'a [u8]> {
    let mut packed = [0; MAX_PACKED];
    let packed = pack(number, content, &mut packed)?;
    let mut plain = [0; MAX_PLAIN];
    let end = packed.len();
    plain[..end].copy_from_slice(packed);
    plain[end..end + SUM].copy_from_slice(&checksum(packed).to_le_bytes());
    let encoded = cobs::encode(&plain[..end + SUM], &mut buffer[1..]);
    buffer[0] = 0;
    buffer[encoded + 1] = 0;
    Some(&buffer[..encoded + 2])
}

/// Puts frames together from single bytes.
pub struct Receiver {
    buffer: [u8; MAX_FRAME],
    used: usize,
    too_long: bool,
}

impl Default for Receiver {
    fn default() -> Self {
        Self::new()
    }
}

impl Receiver {
    pub const fn new() -> Self {
        Self {
            buffer: [0; MAX_FRAME],
            used: 0,
            too_long: false,
        }
    }

    /// Returns a frame when `byte` completes one whose checksum is right.
    pub fn push<T: DeserializeOwned>(&mut self, byte: u8) -> Option<Frame<T>> {
        if byte != 0 {
            match self.buffer.get_mut(self.used) {
                Some(free) => {
                    *free = byte;
                    self.used += 1;
                }
                None => self.too_long = true,
            }
            return None;
        }
        let used = core::mem::take(&mut self.used);
        if core::mem::take(&mut self.too_long) {
            return None;
        }
        read(&mut self.buffer[..used])
    }
}

fn read<T: DeserializeOwned>(encoded: &mut [u8]) -> Option<Frame<T>> {
    let length = cobs::decode_in_place(encoded).ok()?;
    let (checked, sum) = encoded.get(..length)?.split_last_chunk::<SUM>()?;
    if checksum(checked).to_le_bytes() != *sum {
        return None;
    }
    unpack(checked)
}

/// What a device says to a request that it cannot read.
pub fn refusal(request: &Frame<Request>) -> Reply {
    Reply::Refused(if request.version == VERSION {
        Refusal::NotUnderstood
    } else {
        Refusal::OtherVersion
    })
}

/// CRC-32 as in Ethernet and ZIP.
pub fn checksum(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |sum, &byte| {
        (0..8).fold(sum ^ u32::from(byte), |sum, _| {
            (sum >> 1) ^ ((sum & 1) * 0xEDB8_8320)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        By, Event, Function, Functions, Health, Kind, MAX_EVENTS, MAX_FUNCTIONS, MAX_NAME,
        MAX_OWNERS, MAX_PARTS, MAX_RULES, MAX_TARGETS, MAX_VALUES, Managers, Name, Owner,
        PICTURE_PART, Part, Picture, PublicKey, Pull, Rights, Rule, TIMES, Target, Value, When,
    };

    fn push_all<T: DeserializeOwned>(receiver: &mut Receiver, data: &[u8]) -> Vec<Frame<T>> {
        data.iter()
            .filter_map(|&byte| receiver.push(byte))
            .collect()
    }

    /// With the zero byte that ends a frame.
    fn encoded(plain: &[u8]) -> Vec<u8> {
        let mut data = vec![0; cobs::max_encoding_length(plain.len())];
        let length = cobs::encode(plain, &mut data);
        data.truncate(length);
        data.push(0);
        data
    }

    fn largest() -> Request {
        let name = Name::try_from("x".repeat(MAX_NAME).as_str()).unwrap();
        let function = Function {
            name,
            pin: 255,
            kind: Kind::Input {
                active_low: true,
                pull: Pull::Down,
            },
        };
        let mut functions = Functions::new();
        for _ in 0..MAX_FUNCTIONS {
            functions.push(function.clone()).unwrap();
        }
        Request::Describe(functions)
    }

    #[test]
    fn checksum_is_the_common_one() {
        assert_eq!(checksum(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn messages_arrive_between_other_text() {
        let mut buffer = [0; MAX_FRAME];
        let mut line = b"ESP-ROM:esp32c3-api1\r\nboot:0xd".to_vec();
        line.extend(write(7, &largest(), &mut buffer).unwrap());
        line.extend(b"panic!");
        line.extend(write(8, &Request::About, &mut buffer).unwrap());
        let frames = push_all::<Request>(&mut Receiver::new(), &line);
        assert_eq!(
            frames,
            [
                Frame {
                    version: VERSION,
                    number: 7,
                    content: Some(largest())
                },
                Frame {
                    version: VERSION,
                    number: 8,
                    content: Some(Request::About)
                },
            ]
        );
    }

    #[test]
    fn the_longest_answers_about_parts_fit() {
        let part = Part {
            address: 127,
            name: "x".repeat(16).as_str().try_into().unwrap(),
            certain: true,
            works: true,
        };
        let value = Value {
            what: part.name.clone(),
            unit: "x".repeat(8).as_str().try_into().unwrap(),
            thousandths: i32::MIN,
        };
        let name = Name::try_from("x".repeat(MAX_NAME).as_str()).unwrap();
        let rule = Rule {
            output: name.clone(),
            runs: true,
            when: When::Pressed {
                input: name,
                time: *TIMES.end(),
            },
            longest: Some(*TIMES.end()),
        };
        let target = Target {
            name: rule.output.clone(),
            key: PublicKey([0xFF; 32]),
            ipv6: Some(core::net::Ipv6Addr::LOCALHOST),
            ipv4: Some(core::net::Ipv4Addr::BROADCAST),
            function: rule.output.clone(),
            safe: true,
        };
        let event = Event {
            number: u32::MAX,
            time: u32::MAX,
            output: rule.output.clone(),
            desired: true,
            by: By::Neighbor,
            reported: Some(true),
        };
        let owner = Owner {
            key: PublicKey([0xFF; 32]),
            name: rule.output.clone(),
            rights: Rights::ALL,
        };
        let health = Health {
            address: 0xFF,
            name: part.name.clone(),
            works: true,
            age: Some(u32::MAX),
            since: u32::MAX,
            losses: u16::MAX,
        };
        for reply in [
            Reply::Managers(Managers {
                number: u32::MAX,
                counter: u32::MAX,
                all: core::iter::repeat_n(owner, MAX_OWNERS).collect(),
                leader: Some(PublicKey([0xFF; 32])),
            }),
            Reply::Found(core::iter::repeat_n(part, MAX_PARTS).collect()),
            Reply::Health(core::iter::repeat_n(health, MAX_PARTS).collect()),
            Reply::Measured(core::iter::repeat_n(value, MAX_VALUES).collect()),
            Reply::Rules(core::iter::repeat_n(rule, MAX_RULES).collect()),
            Reply::Targets(core::iter::repeat_n(target, MAX_TARGETS).collect()),
            Reply::Events(core::iter::repeat_n(event, MAX_EVENTS).collect()),
            Reply::Picture(Picture {
                address: 0xFF,
                width: u16::MAX,
                height: u16::MAX,
                turn: 0xFF,
                dots: [0; PICTURE_PART].into_iter().collect(),
            }),
        ] {
            assert!(write(1, &reply, &mut [0; MAX_FRAME]).is_some());
        }
    }

    #[test]
    fn a_changed_bit_is_noticed() {
        let mut buffer = [0; MAX_FRAME];
        let request = Request::Switch {
            name: Name::try_from("light").unwrap(),
            on: true,
        };
        let frame = write(1, &request, &mut buffer).unwrap();
        for index in 0..frame.len() {
            for bit in 0..8 {
                let mut changed = frame.to_vec();
                changed[index] ^= 1 << bit;
                assert_eq!(
                    push_all::<Request>(&mut Receiver::new(), &changed),
                    [],
                    "{index} {bit}"
                );
            }
        }
    }

    #[test]
    fn a_packed_message_is_read_only_as_a_whole() {
        let mut buffer = [0; MAX_PACKED];
        let packed = pack(7, &largest(), &mut buffer).unwrap();
        let frame = unpack::<Request>(packed).unwrap();
        assert_eq!((frame.number, frame.content), (7, Some(largest())));
        for length in 0..packed.len() {
            let frame = unpack::<Request>(&packed[..length]);
            assert!(frame.is_none_or(|frame| frame.content.is_none()));
        }
        let longer = [packed, &[0]].concat();
        assert_eq!(unpack::<Request>(&longer).unwrap().content, None);
    }

    #[test]
    fn another_version_is_recognized() {
        let mut plain = vec![VERSION + 1, 5, 0, 99, 99];
        plain.extend(checksum(&plain).to_le_bytes());
        let line = encoded(&plain);
        let frames = push_all::<Request>(&mut Receiver::new(), &line);
        assert_eq!(
            frames,
            [Frame {
                version: VERSION + 1,
                number: 5,
                content: None
            }]
        );
        assert_eq!(refusal(&frames[0]), Reply::Refused(Refusal::OtherVersion));
    }

    #[test]
    fn a_frame_without_end_does_no_harm() {
        let mut receiver = Receiver::new();
        assert_eq!(
            push_all::<Request>(&mut receiver, &vec![1; 10 * MAX_FRAME]),
            []
        );
        let mut buffer = [0; MAX_FRAME];
        let frame = write(2, &Request::About, &mut buffer).unwrap();
        assert_eq!(push_all::<Request>(&mut receiver, frame).len(), 1);
    }

    #[test]
    fn random_content_with_a_right_checksum_does_no_harm() {
        let mut state = 1u32;
        let mut random = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        };
        for _ in 0..50_000 {
            let mut plain = vec![VERSION, 0, 0];
            let length = random() % 64;
            plain.extend((0..length).map(|_| random() % 40));
            plain.extend(checksum(&plain).to_le_bytes());
            let line = encoded(&plain);
            assert_eq!(push_all::<Request>(&mut Receiver::new(), &line).len(), 1);
            assert_eq!(push_all::<Reply>(&mut Receiver::new(), &line).len(), 1);
        }
    }
}
