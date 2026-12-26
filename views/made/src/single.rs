//! What single values mean as numbers, texts, times and dates.

use alloc::{format, string::String};
use core::cmp::Ordering;
use evolos_views::description::Single;

/// Bytes of one text.
pub const LONGEST: usize = 2000;

const DAY: f64 = 86_400.0;

pub fn blank() -> Single {
    Single::Text(String::new())
}

pub fn is_true(single: &Single) -> bool {
    match single {
        Single::Number(number) => *number != 0.0 && !number.is_nan(),
        Single::Text(text) => !text.is_empty(),
        Single::Flag(flag) => *flag,
    }
}

/// Nothing counts as 0, and words are no number at all.
pub fn number(single: &Single) -> f64 {
    match single {
        Single::Number(number) => *number,
        Single::Flag(flag) => f64::from(u8::from(*flag)),
        Single::Text(text) if text.trim().is_empty() => 0.0,
        Single::Text(text) => read_number(text).unwrap_or(f64::NAN),
    }
}

/// Reads a number that a person typed, also with a decimal comma.
pub fn read_number(text: &str) -> Option<f64> {
    let text = text.trim();
    let is_plain = |byte| matches!(byte, b'0'..=b'9' | b'.' | b',' | b'-' | b'+');
    if text.len() > 40 || !text.bytes().all(is_plain) {
        return None;
    }
    text.replacen(',', ".", 1).parse().ok()
}

pub fn text(single: Single) -> String {
    match single {
        Single::Number(number) => shown(number),
        Single::Text(text) => text,
        Single::Flag(flag) => if flag { "yes" } else { "no" }.into(),
    }
}

pub fn cut(mut text: String) -> String {
    if text.len() > LONGEST {
        text.truncate(text.floor_char_boundary(LONGEST));
    }
    text
}

/// A number the way a person would write it.
pub fn shown(number: f64) -> String {
    if !number.is_finite() {
        return "-".into();
    }
    let size = number.abs();
    if size >= 1e15 {
        return format!("{number:.3e}");
    }
    let exact = without_zeros(format!("{number:.6}"));
    let difference = exact.parse().map_or(0.0, |near: f64| (near - number).abs());
    if difference <= size * 1e-9 {
        return exact;
    }
    let decimals = if size >= 1.0 {
        2
    } else {
        (2.0 - libm::floor(libm::log10(size))).clamp(2.0, 12.0) as usize
    };
    without_zeros(format!("{number:.decimals$}"))
}

fn without_zeros(text: String) -> String {
    let short = text.trim_end_matches('0').trim_end_matches('.');
    if short == "-0" {
        "0".into()
    } else {
        short.into()
    }
}

/// With exactly so many decimal places.
pub fn fixed(number: f64, places: f64) -> String {
    if !number.is_finite() || number.abs() >= 1e15 {
        return shown(number);
    }
    let places = decimal_places(places);
    let text = format!("{:.*}", places as usize, round(number, places));
    if text.bytes().all(|byte| matches!(byte, b'-' | b'0' | b'.')) {
        return text.replace('-', "");
    }
    text
}

fn decimal_places(places: f64) -> f64 {
    if places.is_nan() {
        0.0
    } else {
        libm::floor(places.clamp(0.0, 10.0))
    }
}

/// Halves go away from 0, also if the number is a little too small to be one.
pub fn round(number: f64, places: f64) -> f64 {
    let scale = libm::pow(10.0, decimal_places(places));
    let scaled = number * scale;
    let near = libm::round(scaled + libm::copysign(scaled.abs() * 1e-14, scaled));
    if near.is_finite() {
        near / scale
    } else {
        number
    }
}

/// The noise in the last digits of a number of this size.
fn noise(size: f64) -> f64 {
    size.abs() * 1e-12
}

/// Without noise that is left where numbers cancel each other out.
pub fn add(one: f64, other: f64) -> f64 {
    let sum = one + other;
    if sum.abs() < one.abs() * 1e-14 {
        0.0
    } else {
        sum
    }
}

/// What a division leaves, from noise as well.
pub fn rest(one: f64, other: f64) -> f64 {
    let rest = libm::fmod(one, other);
    let noise = noise(one).min(other.abs() * 1e-6).min(1e-6);
    if rest.abs() <= noise || other.abs() - rest.abs() <= noise {
        0.0
    } else {
        rest
    }
}

/// The next whole number below, or the one that is only missed by noise.
pub fn floor(number: f64) -> f64 {
    let near = libm::round(number);
    if (near - number).abs() <= noise(number).min(1e-6) {
        near
    } else {
        libm::floor(number)
    }
}

/// For numbers that move in steps, so that no noise adds up.
pub fn clean(number: f64) -> f64 {
    if number.abs() < 1e5 && number.abs() > 1e-3 {
        round(number, 10.0)
    } else {
        number
    }
}

pub fn is_equal(one: &Single, other: &Single) -> bool {
    use Single::*;
    match (one, other) {
        (Text(one), Text(other)) => {
            let (one, other) = (one.trim(), other.trim());
            one == other || one.to_lowercase() == other.to_lowercase()
        }
        (Text(text), Number(number)) | (Number(number), Text(text)) => {
            read_number(text).is_some_and(|read| is_close(read, *number))
        }
        (Text(text), Flag(flag)) | (Flag(flag), Text(text)) => {
            let meanings = if *flag {
                ["yes", "true"]
            } else {
                ["no", "false"]
            };
            meanings.contains(&text.trim())
        }
        _ => is_close(number(one), number(other)),
    }
}

fn is_close(one: f64, other: f64) -> bool {
    one == other || (one - other).abs() < noise(one.abs().max(other.abs()))
}

/// Numbers by size, words by the alphabet.
pub fn order(one: &Single, other: &Single) -> Option<Ordering> {
    if let (Single::Text(one), Single::Text(other)) = (one, other)
        && (read_number(one).is_none() || read_number(other).is_none())
    {
        return Some(one.to_lowercase().cmp(&other.to_lowercase()));
    }
    let (one, other) = (number(one), number(other));
    if is_close(one, other) {
        return Some(Ordering::Equal);
    }
    one.partial_cmp(&other)
}

/// A span of time such as 1:05 or 1:02:03.
pub fn minutes(seconds: f64) -> String {
    if !seconds.is_finite() || seconds.abs() >= 1e12 {
        return "-".into();
    }
    let sign = if seconds <= -1.0 { "-" } else { "" };
    let all = floor(seconds.abs()) as u64;
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    if hours > 0 {
        format!("{sign}{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{sign}{minutes}:{seconds:02}")
    }
}

/// The time of day.
pub fn time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds.abs() >= 1e12 {
        return "-".into();
    }
    let minutes = (floor(seconds / 60.0) as i64).rem_euclid(24 * 60);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The day in the calendar, such as 2026-03-01.
pub fn date(single: &Single) -> String {
    let days = days(single);
    if !days.is_finite() || days.abs() >= 1e7 {
        return "-".into();
    }
    let (year, month, day) = calendar(days as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The year, the month and the day, from the days since 1970.
pub fn calendar(days: i64) -> (i64, i64, i64) {
    // Counts from the first of March, so that a leap day is the last one.
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Days since 1970, of a date or of seconds.
pub fn days(single: &Single) -> f64 {
    match single {
        Single::Text(text) => read_date(text).unwrap_or(f64::NAN),
        other => floor(number(other) / DAY),
    }
}

/// Reads 2026-03-01 or 1.3.2026. A short year is one of this century.
fn read_date(text: &str) -> Option<f64> {
    let text = text.trim();
    let sign = if text.contains('-') { '-' } else { '.' };
    let mut parts = text.split(sign).map(|part| part.parse::<u16>().ok());
    let (first, month, last) = (parts.next()??, parts.next()??, parts.next()??);
    let (year, day) = if sign == '-' {
        (first, last)
    } else {
        (last, first)
    };
    let year = if year < 100 { year + 2000 } else { year };
    let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let longest = match month {
        2 => 28 + u16::from(is_leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if parts.next().is_some() || !(1..=longest).contains(&day) || year > 9999 {
        return None;
    }
    let (year, month, day) = (i64::from(year), i64::from(month), i64::from(day));
    let year = year - i64::from(month <= 2);
    let month = (month + 9) % 12;
    let of_year = (153 * month + 2) / 5 + day - 1;
    Some((365 * year + year / 4 - year / 100 + year / 400 + of_year - 719_468) as f64)
}
