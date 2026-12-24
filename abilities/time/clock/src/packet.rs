//! Packets of the Network Time Protocol, version 4, as in RFC 4330 and 5905.

use alloc::vec::Vec;
use core::time::Duration;

pub const LENGTH: usize = 48;

/// From 1900, where NTP begins, to 1970.
const UNIX: i64 = 2_208_988_800;
const SECOND: i64 = 1_000_000;
const CLIENT: u8 = 3;
const SERVER: u8 = 4;
const VERSION: u8 = 4;
/// Longer ways make the time too vague.
const LONGEST_WAY: Duration = Duration::from_secs(1);
/// Two clocks never run at exactly the same speed.
const INEXACT: i64 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Time(Sample),
    /// The server does not want to be asked, or not this often.
    Refusal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// When the steady clock began, in microseconds since 1970.
    pub started: i64,
    /// How long the packets were on their way, in microseconds.
    pub delay: i64,
}

/// A question that tells nothing about this PC. The answer repeats the mark.
pub fn question(mark: u64) -> Vec<u8> {
    let mut packet = [0; LENGTH];
    packet[0] = VERSION << 3 | CLIENT;
    packet[40..].copy_from_slice(&mark.to_be_bytes());
    packet.to_vec()
}

/// Reads an answer. The real time has to be close to `near`, in Unix seconds,
/// because NTP counts from 0 again in 2036.
pub fn read(
    packet: &[u8],
    mark: u64,
    sent: Duration,
    received: Duration,
    near: i64,
) -> Option<Answer> {
    let packet: &[u8; LENGTH] = packet.try_into().ok()?;
    let word = |at: usize| u32::from_be_bytes([0, 1, 2, 3].map(|index| packet[at + index]));
    let long = |at: usize| u64::from(word(at)) << 32 | u64::from(word(at + 4));
    let (leap, version, mode) = (packet[0] >> 6, packet[0] >> 3 & 7, packet[0] & 7);
    if long(24) != mark || version != VERSION || mode != SERVER {
        return None;
    }
    let stratum = packet[1];
    if stratum == 0 {
        let is_refusal = matches!(&packet[12..16], b"DENY" | b"RSTR" | b"RATE");
        return is_refusal.then_some(Answer::Refusal);
    }
    let (root_delay, root_dispersion) = (word(4), word(8));
    const ONE_SECOND: u32 = 1 << 16;
    let is_exact = leap != 3
        && stratum < 16
        && root_delay < ONE_SECOND
        && root_dispersion < ONE_SECOND
        && long(32) != 0
        && long(40) != 0;
    let way = received.checked_sub(sent)?;
    if !is_exact || way > LONGEST_WAY {
        return None;
    }
    let (arrived, answered) = (unix(long(32), near), unix(long(40), near));
    let way = way.as_micros() as i64;
    let served = answered - arrived;
    if !(0..=way + INEXACT).contains(&served) {
        return None;
    }
    let sent = i64::try_from(sent.as_micros()).ok()?;
    Some(Answer::Time(Sample {
        // Both ways took the same time, as far as anybody can tell.
        started: (arrived + answered - way) / 2 - sent,
        delay: (way - served).max(0),
    }))
}

/// Microseconds since 1970, in the era that is closest.
fn unix(time: u64, near: i64) -> i64 {
    let near = near + UNIX;
    let seconds = near + i64::from(((time >> 32) as u32).wrapping_sub(near as u32) as i32);
    let fraction = ((time & u64::from(u32::MAX)) as i64 * SECOND) >> 32;
    (seconds - UNIX) * SECOND + fraction
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const MARK: u64 = 0x0123_4567_89AB_CDEF;
    const NEAR: i64 = 1_798_070_400;

    /// What a good server sends at a time in microseconds since 1970.
    pub fn answer(question: &[u8], arrived: i64, answered: i64) -> Vec<u8> {
        let ntp = |time: i64| {
            let seconds = (time.div_euclid(SECOND) + UNIX) as u32;
            // Rounded up, so that reading it gives the same microsecond.
            let fraction = ((time.rem_euclid(SECOND) << 32) + SECOND - 1) / SECOND;
            (u64::from(seconds) << 32 | fraction as u64).to_be_bytes()
        };
        let mut packet = vec![0; LENGTH];
        packet[..4].copy_from_slice(&[0x24, 2, 6, 0xE8]);
        packet[7] = 9;
        packet[11] = 9;
        packet[12..16].copy_from_slice(b"GPS\0");
        packet[24..32].copy_from_slice(&question[40..48]);
        packet[32..40].copy_from_slice(&ntp(arrived));
        packet[40..48].copy_from_slice(&ntp(answered));
        packet
    }

    fn millis(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn good() -> Vec<u8> {
        let time = (NEAR + 1000) * SECOND;
        answer(&question(MARK), time, time + 2_000)
    }

    fn read_good(packet: &[u8]) -> Option<Answer> {
        read(packet, MARK, millis(5_000), millis(5_042), NEAR)
    }

    #[test]
    fn a_question_only_holds_the_mark() {
        let packet = question(MARK);
        assert_eq!(packet.len(), LENGTH);
        assert_eq!(packet[0], 0b00_100_011);
        assert_eq!(packet[1..40], [0; 39]);
        assert_eq!(packet[40..], MARK.to_be_bytes());
    }

    #[test]
    fn the_way_is_taken_into_account() {
        // Sent at 5 s, 20 ms there, 2 ms at the server, 20 ms back.
        let expected = Sample {
            started: (NEAR + 1000) * SECOND - 5_020_000,
            delay: 40_000,
        };
        assert_eq!(read_good(&good()), Some(Answer::Time(expected)));
    }

    /// This answer came from ptbtime1.ptb.de on 24 December 2026.
    #[test]
    fn a_real_answer_is_understood() {
        let packet = [
            0x2401_00E6_0000_0007_u64,
            0x0000_0001_5054_4200,
            0xEED7_BB3D_3B83_D8AB,
            MARK,
            0xEED7_BB43_8FEB_8CA2,
            0xEED7_BB43_8FF0_A7E8,
        ];
        let packet = packet.map(u64::to_be_bytes).concat();
        let Some(Answer::Time(sample)) = read_good(&packet) else {
            panic!("refused");
        };
        assert_eq!(sample.started, 1_798_126_787_562_226 - 5_021_000);
        assert_eq!(sample.delay, 42_000 - 78);
    }

    #[test]
    fn known_times_are_read_correctly() {
        for (ntp, unix_seconds) in [
            (0x83AA_7E80, 0),
            (0xEEEE_5E80, 1_799_610_368),
            (0xFFFF_FFFF, 2_085_978_495),
            (0, 2_085_978_496),
            (1, 2_085_978_497),
        ] {
            let time = unix(ntp << 32 | 1 << 31, NEAR);
            assert_eq!(time, unix_seconds * SECOND + SECOND / 2, "{ntp:x}");
        }
    }

    #[test]
    fn a_time_across_the_new_era_is_right() {
        let new_era = 2_085_978_496 * SECOND;
        let packet = answer(&question(MARK), new_era - 1_000, new_era + 1_000);
        let Some(Answer::Time(sample)) = read_good(&packet) else {
            panic!("refused");
        };
        assert_eq!(sample.started, new_era - 5_021_000);
        assert_eq!(sample.delay, 40_000);
    }

    #[test]
    fn answers_to_other_questions_are_refused() {
        for other in [0, 1, !MARK, MARK + 1] {
            let packet = answer(&question(other), NEAR * SECOND, NEAR * SECOND);
            assert_eq!(read_good(&packet), None);
        }
        assert_eq!(read_good(&question(MARK)), None, "an echo");
    }

    #[test]
    fn only_good_servers_are_believed() {
        let wrong: [(&str, usize, &[u8]); 12] = [
            ("not synchronized", 0, &[0b11_100_100]),
            ("version 3", 0, &[0b00_011_100]),
            ("a client", 0, &[0b00_100_011]),
            ("a broadcast", 0, &[0b00_100_101]),
            ("stratum 16", 1, &[16]),
            ("stratum 255", 1, &[255]),
            ("far from its source", 4, &[0, 1]),
            ("negative delay", 4, &[0xFF, 0xFF]),
            ("vague", 8, &[0, 1]),
            ("no arrival", 32, &[0; 8]),
            ("no time", 40, &[0; 8]),
            ("answered before it was asked", 32, &[0xFF; 8]),
        ];
        for (reason, at, bytes) in wrong {
            let mut packet = good();
            packet[at..at + bytes.len()].copy_from_slice(bytes);
            assert_eq!(read_good(&packet), None, "{reason}");
        }
        for fine in [0b00_100_100, 0b01_100_100, 0b10_100_100] {
            let mut packet = good();
            packet[0] = fine;
            assert!(read_good(&packet).is_some(), "a leap second may come");
        }
    }

    #[test]
    fn a_refusal_counts_only_as_an_answer() {
        let mut packet = good();
        packet[1] = 0;
        for (code, expected) in [
            (b"DENY", Some(Answer::Refusal)),
            (b"RSTR", Some(Answer::Refusal)),
            (b"RATE", Some(Answer::Refusal)),
            (b"INIT", None),
            (b"XYZ\0", None),
        ] {
            packet[12..16].copy_from_slice(code);
            assert_eq!(read_good(&packet), expected);
        }
        packet[12..16].copy_from_slice(b"DENY");
        packet[24] ^= 1;
        assert_eq!(read_good(&packet), None, "from somebody else");
    }

    #[test]
    fn impossible_ways_are_refused() {
        let read = |sent, received| read(&good(), MARK, sent, received, NEAR);
        assert!(read(millis(0), millis(1_000)).is_some());
        assert_eq!(read(millis(0), millis(1_001)), None, "too slow");
        assert_eq!(read(millis(2), millis(1)), None, "before it was sent");
        assert_eq!(read(Duration::ZERO, Duration::MAX), None);
        assert_eq!(read(Duration::MAX, Duration::MAX), None);
        let time = NEAR * SECOND;
        let slow = answer(&question(MARK), time, time + 60_000);
        assert_eq!(read_good(&slow), None, "longer than the whole way");
    }

    #[test]
    fn any_bytes_do_no_harm() {
        for length in (0..200).filter(|length| *length != LENGTH) {
            assert_eq!(read_good(&vec![0x24; length]), None);
        }
        let mut value = 1u64;
        for _ in 0..200_000 {
            let mut packet = good();
            for _ in 0..4 {
                value = value
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                let at = (value >> 32) as usize % LENGTH;
                packet[at] = (value >> 56) as u8;
            }
            if let Some(Answer::Time(sample)) = read_good(&packet) {
                assert!((0..=1_000_000).contains(&sample.delay));
            }
        }
    }
}
