//! The packets that tell a home network about a unit, and those that ask for
//! one: DNS-SD (RFC 6763) over multicast DNS (RFC 6762).
//!
//! Anybody at home can send such a packet, so nothing in it is believed. It
//! only says where it is worth to try.

use alloc::{format, string::String, vec::Vec};
use core::net::{Ipv4Addr, Ipv6Addr};
use evolos_protocol::{Announcement, UNIT_PORT, unit_name};

/// What EvolOS units are called in DNS-SD.
const SERVICE: [&str; 3] = ["_evolos-unit", "_tcp", "local"];

const A: u16 = 1;
const PTR: u16 = 12;
const TXT: u16 = 16;
const AAAA: u16 = 28;
const SRV: u16 = 33;
const ANY: u16 = 255;

const INTERNET: u16 = 1;
/// Replaces what others remember of this name.
const FLUSH: u16 = 0x8000;
const ANSWER: u16 = 0x8400;
/// How long others may remember it, in seconds.
const MINUTES: u32 = 120;

/// Fits into one frame.
pub const LONGEST: usize = 1400;
/// More would only cost time.
const MOST_RECORDS: usize = 32;

/// What a packet says.
#[derive(Debug, PartialEq, Eq)]
pub enum Packet {
    /// Somebody looks for units, or for the one with this label.
    Question,
    /// These units exist.
    Units(Vec<Announcement>),
}

pub fn question() -> Vec<u8> {
    let mut packet = head(0, 1, 0);
    name(&mut packet, &SERVICE);
    numbers(&mut packet, &[PTR, INTERNET]);
    packet
}

/// With `is_over`, others forget the unit at once.
pub fn answer(
    unit: &Announcement,
    six: Ipv6Addr,
    four: Option<Ipv4Addr>,
    is_over: bool,
) -> Vec<u8> {
    let seconds = if is_over { 0 } else { MINUTES };
    let label = label(unit.id);
    let host = format!("evolos-{label}");
    let own = [&*label, SERVICE[0], SERVICE[1], SERVICE[2]];
    let host = [&*host, SERVICE[2]];

    let mut packet = head(ANSWER, 0, 4 + u16::from(four.is_some()));
    let mut record = |of: &[&str], kind, class, data: Vec<u8>| {
        name(&mut packet, of);
        numbers(&mut packet, &[kind, class]);
        packet.extend(seconds.to_be_bytes());
        numbers(&mut packet, &[data.len() as u16]);
        packet.extend(data);
    };
    let mut to_own = Vec::new();
    name(&mut to_own, &own);
    record(&SERVICE, PTR, INTERNET, to_own);
    let mut place = Vec::new();
    numbers(&mut place, &[0, 0, UNIT_PORT]);
    name(&mut place, &host);
    record(&own, SRV, INTERNET | FLUSH, place);
    let mut about = Vec::new();
    for text in [
        format!("name={}", unit.name),
        format!("number={}", unit.number),
    ] {
        about.push(text.len() as u8);
        about.extend(text.bytes());
    }
    record(&own, TXT, INTERNET | FLUSH, about);
    record(&host, AAAA, INTERNET | FLUSH, six.octets().into());
    if let Some(four) = four {
        record(&host, A, INTERNET | FLUSH, four.octets().into());
    }
    packet
}

/// Understands only what has to do with units.
pub fn read(packet: &[u8]) -> Option<Packet> {
    let [_, _, flags, _, ..] = *packet else {
        return None;
    };
    let mut reader = Reader { packet, at: 4 };
    let counts = [(); 4].map(|()| reader.number());
    let [questions, answers, authorities, more] = counts;
    let (questions, answers) = (usize::from(questions?), usize::from(answers?));
    let others = usize::from(authorities?) + usize::from(more?);
    if questions + answers + others > MOST_RECORDS {
        return None;
    }
    if flags & 0x80 == 0 {
        for _ in 0..questions {
            let of = reader.name()?;
            let (kind, _) = (reader.number()?, reader.number()?);
            if matches!(kind, PTR | SRV | TXT | ANY) && is_ours(&of).is_some() {
                return Some(Packet::Question);
            }
        }
        return None;
    }
    let mut units = Vec::new();
    let mut places = Vec::new();
    for _ in 0..questions {
        reader.name()?;
        reader.bytes(4)?;
    }
    for _ in 0..answers + others {
        let of = reader.name()?;
        let (kind, _) = (reader.number()?, reader.number()?);
        let seconds = u32::from_be_bytes(reader.bytes(4)?.try_into().ok()?);
        let length = reader.number()?;
        let data = reader.bytes(length.into())?;
        let Some(Some(id)) = is_ours(&of) else {
            continue;
        };
        match kind {
            _ if seconds == 0 => {}
            SRV if data.get(4..6) == Some(&UNIT_PORT.to_be_bytes()) => places.push(id),
            TXT => units.extend(about(id, data)),
            _ => {}
        }
    }
    units.retain(|unit: &Announcement| places.contains(&unit.id));
    (!units.is_empty()).then_some(Packet::Units(units))
}

/// `None` if the name has nothing to do with units, and the number of the unit
/// if the name belongs to a single one.
fn is_ours(name: &[Vec<u8>]) -> Option<Option<[u8; 16]>> {
    let at = name.len().checked_sub(SERVICE.len())?;
    let (first, service) = name.split_at(at);
    let is_same = |(label, own): (&Vec<u8>, &&str)| label.eq_ignore_ascii_case(own.as_bytes());
    if !service.iter().zip(&SERVICE).all(is_same) {
        return None;
    }
    match first {
        [] => Some(None),
        [label] => Some(Some(id(label)?)),
        _ => None,
    }
}

fn label(id: [u8; 16]) -> String {
    format!("{:032x}", u128::from_be_bytes(id))
}

fn id(label: &[u8]) -> Option<[u8; 16]> {
    let is_fine = label.len() == 32 && label.iter().all(u8::is_ascii_hexdigit);
    let text = str::from_utf8(label).ok().filter(|_| is_fine)?;
    Some(u128::from_str_radix(text, 16).ok()?.to_be_bytes())
}

fn about(id: [u8; 16], mut data: &[u8]) -> Option<Announcement> {
    let (mut name, mut number) = (None, None);
    while let Some((&length, rest)) = data.split_first() {
        let (text, rest) = rest.split_at_checked(length.into())?;
        data = rest;
        match str::from_utf8(text).ok().and_then(|it| it.split_once('=')) {
            Some(("name", text)) => name = unit_name(text),
            Some(("number", text)) => number = text.parse().ok(),
            _ => {}
        }
    }
    Some(Announcement {
        id,
        name: name?,
        number: number?,
    })
}

fn head(flags: u16, questions: u16, answers: u16) -> Vec<u8> {
    let mut packet = Vec::new();
    numbers(&mut packet, &[0, flags, questions, answers, 0, 0]);
    packet
}

fn numbers(packet: &mut Vec<u8>, numbers: &[u16]) {
    packet.extend(numbers.iter().flat_map(|number| number.to_be_bytes()));
}

fn name(packet: &mut Vec<u8>, labels: &[&str]) {
    for label in labels {
        packet.push(label.len() as u8);
        packet.extend(label.bytes());
    }
    packet.push(0);
}

struct Reader<'a> {
    packet: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let bytes = self.packet.get(self.at..self.at + count)?;
        self.at += count;
        Some(bytes)
    }

    fn number(&mut self) -> Option<u16> {
        let bytes = self.bytes(2)?;
        Some(u16::from_be_bytes(bytes.try_into().ok()?))
    }

    /// Names can refer to earlier parts of the packet.
    fn name(&mut self) -> Option<Vec<Vec<u8>>> {
        /// More than any name that matters here has. Also ends circles.
        const MOST: usize = 16;
        let mut labels = Vec::new();
        let mut behind = None;
        for _ in 0..2 * MOST {
            let length = *self.bytes(1)?.first()?;
            match length {
                0 => {
                    self.at = behind.unwrap_or(self.at);
                    return (labels.len() <= MOST).then_some(labels);
                }
                1..=63 => labels.push(self.bytes(length.into())?.into()),
                0xC0.. => {
                    let low = *self.bytes(1)?.first()?;
                    behind.get_or_insert(self.at);
                    self.at = usize::from(length & 0x3F) << 8 | usize::from(low);
                }
                _ => return None,
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::MAX_UNIT_NAME;

    const SIX: Ipv6Addr = Ipv6Addr::new(0xFE80, 0, 0, 0, 0, 0xFF, 0xFE00, 7);
    const FOUR: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 7);

    fn unit(name: &str) -> Announcement {
        Announcement {
            id: *b"\x00\x01unit of a home",
            name: name.into(),
            number: 7,
        }
    }

    #[test]
    fn an_answer_says_all_about_the_unit() {
        for name in [
            "Our home",
            "Zuhause = schön",
            &"ü".repeat(MAX_UNIT_NAME / 2),
        ] {
            let packet = answer(&unit(name), SIX, Some(FOUR), false);
            assert!(packet.len() < LONGEST);
            assert_eq!(read(&packet), Some(Packet::Units([unit(name)].into())));
        }
    }

    #[test]
    fn a_question_is_one_and_not_an_answer() {
        assert_eq!(read(&question()), Some(Packet::Question));
        let mut other = question();
        // Printers are not our business.
        other[13..20].copy_from_slice(b"_printe");
        assert_eq!(read(&other), None);
    }

    #[test]
    fn a_unit_that_says_goodbye_is_not_found() {
        assert_eq!(read(&answer(&unit("Home"), SIX, None, true)), None);
    }

    #[test]
    fn a_unit_at_another_port_is_not_found() {
        let mut packet = answer(&unit("Home"), SIX, None, false);
        let port = UNIT_PORT.to_be_bytes();
        let at = packet.windows(2).position(|part| part == port).unwrap();
        packet[at..at + 2].copy_from_slice(&443u16.to_be_bytes());
        assert_eq!(read(&packet), None);
    }

    /// Other programs shorten names like this.
    #[test]
    fn names_can_refer_to_earlier_ones() {
        let unit = unit("Home");
        let mut packet = head(ANSWER, 0, 2);
        name(
            &mut packet,
            &[&label(unit.id), "_EVOLOS-unit", "_tcp", "local"],
        );
        numbers(&mut packet, &[SRV, INTERNET, 0, 120, 7, 0, 0, UNIT_PORT]);
        packet.push(0);
        packet.extend([0xC0, 12]);
        let text = b"\x09name=Home\x08number=7";
        numbers(&mut packet, &[TXT, INTERNET, 0, 120, text.len() as u16]);
        packet.extend(text);
        assert_eq!(read(&packet), Some(Packet::Units([unit].into())));
    }

    #[test]
    fn no_packet_can_do_harm() {
        let fine = answer(&unit("Home"), SIX, Some(FOUR), false);
        for end in 0..fine.len() {
            assert_eq!(read(&fine[..end]), None);
        }
        for at in 0..fine.len() {
            for value in [0, 1, 0x3F, 0x7F, 0xC0, 0xFF] {
                let mut broken = fine.clone();
                broken[at] = value;
                read(&broken);
            }
        }
        // A name that refers to itself.
        let mut circle = head(0, 1, 0);
        circle.extend([0xC0, 12, 0, 12, 0, 1]);
        assert_eq!(read(&circle), None);
        let mut many = question();
        many[4..6].copy_from_slice(&u16::MAX.to_be_bytes());
        assert_eq!(read(&many), None);
    }
}
