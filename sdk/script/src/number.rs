//! Numbers as text and back, the way JavaScript writes them.

use alloc::{
    format,
    string::{String, ToString},
};
use core::fmt::Write;

/// Adds the shortest text that means exactly this number.
pub fn write(number: f64, into: &mut String) {
    if number == 0.0 {
        return into.push('0');
    }
    if !number.is_finite() {
        return into.push_str(if number.is_nan() {
            "NaN"
        } else if number > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        });
    }
    if libm::fabs(number) < 1e15 && libm::trunc(number) == number {
        let _ = write!(into, "{}", number as i64);
        return;
    }
    // Rust finds the shortest digits, JavaScript decides where the point is.
    let short = format!("{number:e}");
    let (digits, power) = short.split_once('e').unwrap_or((&short, "0"));
    let power: i32 = power.parse().unwrap_or(0);
    if digits.starts_with('-') {
        into.push('-');
    }
    let digits: String = digits.chars().filter(char::is_ascii_digit).collect();
    let count = digits.len() as i32;
    match power {
        0..21 if count <= power + 1 => {
            into.push_str(&digits);
            (count..=power).for_each(|_| into.push('0'));
        }
        0..21 => {
            let (whole, rest) = digits.split_at(power as usize + 1);
            let _ = write!(into, "{whole}.{rest}");
        }
        -6..0 => {
            into.push_str("0.");
            (power + 1..0).for_each(|_| into.push('0'));
            into.push_str(&digits);
        }
        _ => {
            let (first, rest) = digits.split_at(1);
            let point = if rest.is_empty() { "" } else { "." };
            let _ = write!(into, "{first}{point}{rest}e{power:+}");
        }
    }
}

pub fn text(number: f64) -> String {
    let mut text = String::new();
    write(number, &mut text);
    text
}

/// `Number(text)`
pub fn read(text: &str) -> f64 {
    let text = text.trim();
    if text.is_empty() {
        return 0.0;
    }
    let bytes = text.as_bytes();
    if let [b'0', kind, ..] = bytes
        && let Some(base) = base(*kind)
    {
        return whole(&text[2..], base).unwrap_or(f64::NAN);
    }
    let plain = text.strip_prefix(['+', '-']).unwrap_or(text);
    if plain == "Infinity" {
        return if bytes[0] == b'-' {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    // Rust also reads words such as "inf".
    if !plain.starts_with(|first: char| first.is_ascii_digit() || first == '.') {
        return f64::NAN;
    }
    text.parse().unwrap_or(f64::NAN)
}

/// The place in a list that a text such as "12" stands for.
pub fn read_place(text: &str) -> Option<usize> {
    let is_plain = matches!(text.as_bytes(), [b'0'] | [b'1'..=b'9', ..]);
    if is_plain { text.parse().ok() } else { None }
}

/// The base that a letter after a zero stands for.
pub fn base(letter: u8) -> Option<u32> {
    match letter {
        b'x' | b'X' => Some(16),
        b'o' | b'O' => Some(8),
        b'b' | b'B' => Some(2),
        _ => None,
    }
}

/// All digits of a whole number in some base.
pub fn whole(digits: &str, base: u32) -> Option<f64> {
    if digits.is_empty() {
        return None;
    }
    digits.chars().try_fold(0.0, |number, digit| {
        Some(number * f64::from(base) + f64::from(digit.to_digit(base)?))
    })
}

/// `parseInt(text, base)`
pub fn read_whole(text: &str, base: f64) -> f64 {
    let text = text.trim_start();
    let (sign, text) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text.strip_prefix('+').unwrap_or(text)),
    };
    let base = to_int(base);
    let hex = text.strip_prefix("0x").or(text.strip_prefix("0X"));
    let (base, text) = match (base, hex) {
        (0 | 16, Some(rest)) => (16, rest),
        (0, None) => (10, text),
        (2..=36, _) => (base as u32, text),
        _ => return f64::NAN,
    };
    let end = text
        .find(|digit: char| !digit.is_digit(base))
        .unwrap_or(text.len());
    let digits = &text[..end];
    let number = if base == 10 {
        digits.parse().ok()
    } else {
        whole(digits, base)
    };
    number.map_or(f64::NAN, |number| sign * number)
}

/// `parseFloat(text)`
pub fn read_start(text: &str) -> f64 {
    let text = text.trim_start();
    let bytes = text.as_bytes();
    let digits = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    };
    let sign = usize::from(matches!(bytes, [b'+' | b'-', ..]));
    if text[sign..].starts_with("Infinity") {
        return read(&text[..sign + 8]);
    }
    let mut end = digits(sign);
    let mut any = end > sign;
    if bytes.get(end) == Some(&b'.') {
        let after = digits(end + 1);
        any |= after > end + 1;
        end = after;
    }
    if !any {
        return f64::NAN;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let after = digits(end + 1 + sign);
        if after > end + 1 + sign {
            end = after;
        }
    }
    text[..end].parse().unwrap_or(f64::NAN)
}

/// Bits of a whole number, as the bit operators see them.
pub fn to_int(number: f64) -> i32 {
    if libm::fabs(number) < 2_147_483_648.0 {
        return number as i32;
    }
    // From here on all bits that count are zero.
    if number.is_nan() || libm::fabs(number) >= 1e26 {
        return 0;
    }
    libm::fmod(libm::trunc(number), 4_294_967_296.0) as i64 as i32
}

/// `number.toFixed(digits)`, for up to 100 digits.
pub fn fixed(number: f64, digits: usize) -> String {
    if !number.is_finite() || libm::fabs(number) >= 1e21 {
        return text(number);
    }
    let scaled = libm::scalbn(number, digits as i32 + 1);
    let is_half =
        libm::trunc(scaled) == scaled && format!("{number:.*}", digits + 1).ends_with('5');
    let rounded = if is_half { away(number) } else { number };
    let mut written = format!("{rounded:.digits$}");
    let is_zero = written
        .bytes()
        .all(|byte| matches!(byte, b'-' | b'0' | b'.'));
    if is_zero && number == 0.0 {
        written.retain(|letter| letter != '-');
    }
    written
}

/// The next number further from zero. Rust rounds an exact half to the even
/// neighbor, JavaScript away from zero, and this one is above the half.
fn away(number: f64) -> f64 {
    if number < 0.0 {
        number.next_down()
    } else {
        number.next_up()
    }
}

/// `number.toPrecision(digits)`, for 1 to 100 digits.
pub fn precise(number: f64, digits: usize) -> String {
    if !number.is_finite() {
        return text(number);
    }
    // The digits after a half are all zero, and no number has more than these.
    let long = format!("{number:.*e}", digits + 60);
    let after = long.split_once('e').map_or("", |(front, _)| front);
    let after = &after[after.len() - 61..];
    let is_half = after.starts_with('5') && after[1..].bytes().all(|digit| digit == b'0');
    let number = if is_half { away(number) } else { number };
    let short = format!("{number:.*e}", digits - 1);
    let (front, power) = short.split_once('e').unwrap_or((&short, "0"));
    let power: i32 = power.parse().unwrap_or(0);
    if power < -6 || power >= digits as i32 {
        return format!("{front}e{power:+}");
    }
    format!("{number:.*}", (digits as i32 - 1 - power) as usize)
}

/// `number.toString(base)`
pub fn in_base(number: f64, base: u32) -> String {
    if base == 10 || !number.is_finite() {
        return text(number);
    }
    let digit = |value: f64| char::from_digit(value as u32, base).unwrap_or('0');
    let base = f64::from(base);
    let mut whole = libm::trunc(libm::fabs(number));
    let mut rest = libm::fabs(number) - whole;
    let mut front = String::new();
    while whole >= 1.0 {
        front.push(digit(libm::fmod(whole, base)));
        whole = libm::trunc(whole / base);
    }
    if front.is_empty() {
        front.push('0');
    }
    let mut written: String = front.chars().rev().collect();
    if number < 0.0 {
        written.insert(0, '-');
    }
    if rest > 0.0 {
        written.push('.');
        // As many digits as this number can tell apart.
        let mut error = (libm::fabs(number) * f64::EPSILON / 2.0).max(f64::MIN_POSITIVE);
        while rest > 0.0 && written.len() < 1100 {
            rest *= base;
            error *= base;
            let mut next = libm::trunc(rest);
            rest -= next;
            let ends = rest < error || 1.0 - rest < error;
            if ends && (rest > 0.5 || (rest == 0.5 && next % 2.0 == 1.0)) {
                next += 1.0;
            }
            written.push(digit(next.min(base - 1.0)));
            if ends {
                break;
            }
        }
    }
    written
}

/// `number.toLocaleString()`: groups of three digits, and from `least` to
/// `most` digits after the point.
pub fn grouped(number: f64, least: usize, most: usize, german: bool) -> String {
    if !number.is_finite() {
        return if number.is_nan() {
            "NaN".to_string()
        } else if number > 0.0 {
            "∞".to_string()
        } else {
            "-∞".to_string()
        };
    }
    let written = fixed(number, most.max(least));
    let (whole, rest) = written.split_once('.').unwrap_or((&written, ""));
    let mut rest = rest.to_string();
    while rest.len() > least && rest.ends_with('0') {
        rest.pop();
    }
    let (group, point) = if german { ('.', ',') } else { (',', '.') };
    let digits = whole.trim_start_matches('-');
    let mut text = String::new();
    if whole.starts_with('-') {
        text.push('-');
    }
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            text.push(group);
        }
        text.push(digit);
    }
    if !rest.is_empty() {
        text.push(point);
        text.push_str(&rest);
    }
    text
}
