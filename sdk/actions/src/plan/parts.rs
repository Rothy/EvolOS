//! Reads the parts of a plan as people and models write them: times, days, limits and
//! how long. What can mean two things is not read at all.

use alloc::{string::String, vec::Vec};
use evolos_protocol::{EVERY_DAY, LONGEST, MINUTES_OF_DAY, Side, WEEKEND, WORKDAYS};

/// Such as "22:00", "7 pm" or "22 Uhr 30". A "7" alone can be in the morning or in the
/// evening.
pub(super) fn minute(text: &str) -> Option<u16> {
    let text = text.to_lowercase().replace("a.m.", "am");
    let text = text.replace("p.m.", "pm");
    let text = text.trim();
    let text = ["at ", "um ", "@"]
        .iter()
        .find_map(|lead| text.strip_prefix(lead))
        .unwrap_or(text)
        .trim();
    match text {
        "noon" | "midday" | "mittag" => return Some(12 * 60),
        "midnight" | "mitternacht" => return Some(0),
        _ => {}
    }
    let half = |end| text.strip_suffix(end).map(str::trim_end);
    let (text, is_evening) = match (half("am"), half("pm")) {
        (Some(rest), _) => (rest, Some(false)),
        (_, Some(rest)) => (rest, Some(true)),
        _ => (text, None),
    };
    let (hour, minute, is_clear) = match text.split_once("uhr") {
        Some((hour, "")) => {
            let (hour, minute) = hour_and_minute(hour.trim())?;
            (hour, minute.unwrap_or(0), true)
        }
        Some((hour, minute)) => (number(hour.trim())?, number(minute.trim())?, true),
        None => {
            let (hour, minute) = hour_and_minute(text)?;
            (hour, minute.unwrap_or(0), minute.is_some())
        }
    };
    let hour = match is_evening {
        Some(true) if (1..=12).contains(&hour) => hour % 12 + 12,
        Some(true) if hour < 13 => return None,
        Some(false) if hour > 12 => return None,
        Some(false) => hour % 12,
        None if !is_clear && hour < 13 => return None,
        _ => hour,
    };
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

/// The same for the end of a time, which can be the end of the day.
pub(super) fn minute_of_end(text: &str) -> Option<u16> {
    let is_end_of_day = matches!(text.trim(), "24:00" | "24 Uhr" | "24 uhr");
    let end = is_end_of_day.then_some(MINUTES_OF_DAY);
    end.or_else(|| minute(text))
        .map(|minute| minute % MINUTES_OF_DAY)
}

/// "22:30", "22.30" and "22:30:00", or only an hour.
fn hour_and_minute(text: &str) -> Option<(u16, Option<u16>)> {
    let mut parts = text.split([':', '.']);
    let hour = number(parts.next()?)?;
    let minute = match parts.next() {
        Some(text) if text.len() == 2 => Some(number(text)?),
        Some(_) => return None,
        None => None,
    };
    let is_whole = matches!(parts.next(), None | Some("00")) && parts.next().is_none();
    is_whole.then_some((hour, minute))
}

pub(super) fn number(text: &str) -> Option<u16> {
    let is_one = (1..=2).contains(&text.len()) && text.bytes().all(|one| one.is_ascii_digit());
    is_one.then(|| text.parse().ok()).flatten()
}

const SUN: [&str; 8] = [
    "sunset",
    "sunrise",
    "sundown",
    "dusk",
    "dawn",
    "sonnenuntergang",
    "sonnenaufgang",
    "dämmerung",
];

pub(super) fn is_about_the_sun(text: &str) -> bool {
    let text = text.to_lowercase();
    SUN.iter().any(|word| text.contains(word))
}

/// From Monday on, as people shorten and bend them.
const WEEK: [&str; 7] = [
    "mon monday mondays mo montag montags",
    "tue tues tuesday tuesdays tu di dienstag dienstags",
    "wed weds wednesday wednesdays we mi mittwoch mittwochs",
    "thu thur thurs thursday thursdays th do donnerstag donnerstags",
    "fri friday fridays fr freitag freitags",
    "sat saturday saturdays sa samstag samstags sonnabend sonnabends",
    "sun sunday sundays su so sonntag sonntags",
];

pub(super) fn has(all: &str, word: &str) -> bool {
    all.split(' ').any(|one| one == word)
}

/// Monday is 0.
pub(super) fn day(word: &str) -> Option<u32> {
    let place = WEEK.iter().position(|names| has(names, word))?;
    u32::try_from(place).ok()
}

/// Such as "every day", "Mon-Fri" or "Tuesday and Sunday". Bit 0 is Monday. In "every day
/// from Monday to Friday", the days with a name count. What can mean two things is `None`.
pub(super) fn days(text: &str) -> Option<u8> {
    const TO: &str = "- to till until through bis";
    const AND: &str = "and und";
    const SMALL: &str = "every each on the from all jeden jede jeder am an von alle";
    let text = text.to_lowercase().replace(['–', '-'], " - ");
    let text = text.replace(['&', '+'], " and ");
    let words = text.split(|letter: char| letter.is_whitespace() || ",.;/".contains(letter));
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    // "Monday" and "Mon-Fri", then "workdays", then "every day".
    let (mut named, mut some, mut is_every) = (0, 0, false);
    // "Every day and Sunday" says two things, and "every day, Monday" only one.
    let (mut is_joined, mut was_and) = (false, false);
    let mut place = 0;
    while let Some(&word) = words.get(place) {
        place += 1;
        if has(AND, word) {
            is_joined |= is_every && named | some == 0;
            was_and = true;
            continue;
        }
        if has(SMALL, word) {
            continue;
        }
        if let Some(first) = day(word) {
            named |= 1 << first;
            if words.get(place).is_some_and(|word| has(TO, word)) {
                let last = day(words.get(place + 1)?)?;
                let count = (last + 7 - first) % 7;
                (0..=count).for_each(|next| named |= 1 << ((first + next) % 7));
                place += 2;
            }
        } else {
            match word {
                "day" | "days" | "daily" | "everyday" | "tag" | "tage" | "täglich" => {
                    is_joined |= was_and;
                    is_every = true;
                }
                "workday" | "workdays" | "weekday" | "weekdays" | "werktag" | "werktags"
                | "werktage" | "wochentags" => some |= WORKDAYS,
                "weekend" | "weekends" | "wochenende" | "wochenenden" => some |= WEEKEND,
                _ => return None,
            }
        }
        was_and = false;
    }
    let days = named | some;
    if days == 0 {
        return is_every.then_some(EVERY_DAY);
    }
    // "Workdays and Saturday" are six days, but "workdays, Monday" can be one or five.
    let is_part = named != 0 && named & !some == 0 && named != some;
    (!is_part && !(is_every && is_joined)).then_some(days)
}

/// The state of a contact.
pub(super) fn state(text: &str) -> Option<bool> {
    let text = text.to_lowercase();
    let word = text.split_whitespace().next_back()?;
    let before = text.strip_suffix(word)?.trim();
    let is_known = ["", "is", "goes", "turns", "turned", "ist", "geht"].contains(&before);
    match word {
        _ if !is_known => None,
        "on" | "an" | "ein" => Some(true),
        "off" | "aus" => Some(false),
        _ => None,
    }
}

/// Whether a door or a window is open.
pub(super) fn opening(text: &str) -> Option<bool> {
    let text = text.to_lowercase();
    let text = text.trim();
    match text.strip_prefix("is ").unwrap_or(text) {
        "open" | "opens" | "opened" | "offen" | "auf" => Some(true),
        "closed" | "closes" | "close" | "shut" | "geschlossen" | "zu" => Some(false),
        _ => None,
    }
}

/// Such as "above 21.5 °C", in thousandths and with the unit as sensors say it, or without
/// one. A unit that would need another number, such as °F or kW, is not read.
pub(super) fn limit(text: &str) -> Option<(Side, i32, &'static str)> {
    const WARM: [&str; 7] = [
        "warmer", "hotter", "wärmer", "colder", "cooler", "kälter", "kühler",
    ];
    const SIDES: [(&str, Side); 25] = [
        ("warmer than", Side::Above),
        ("hotter than", Side::Above),
        ("wärmer als", Side::Above),
        ("higher than", Side::Above),
        ("höher als", Side::Above),
        ("colder than", Side::Below),
        ("cooler than", Side::Below),
        ("kälter als", Side::Below),
        ("kühler als", Side::Below),
        ("niedriger als", Side::Below),
        ("weniger als", Side::Below),
        ("fewer than", Side::Below),
        ("above", Side::Above),
        ("over", Side::Above),
        ("more than", Side::Above),
        ("greater than", Side::Above),
        ("über", Side::Above),
        ("mehr als", Side::Above),
        (">", Side::Above),
        ("below", Side::Below),
        ("under", Side::Below),
        ("less than", Side::Below),
        ("lower than", Side::Below),
        ("unter", Side::Below),
        ("<", Side::Below),
    ];
    const UNITS: [(&str, &str); 8] = [
        ("", ""),
        (
            "°C",
            "°c|° c|c|°|degrees|degree|grad|celsius|degrees celsius|grad celsius",
        ),
        ("%", "%|percent|prozent"),
        ("lx", "lx|lux"),
        ("W", "w|watt|watts"),
        ("V", "v|volt|volts"),
        ("ppm", "ppm"),
        ("hPa", "hpa"),
    ];
    let text = text.to_lowercase();
    let text = text.trim();
    let text = text.strip_prefix("is ").unwrap_or(text);
    let found = SIDES.iter().find_map(|(word, side)| {
        let rest = text.strip_prefix(word)?;
        Some((*side, rest.trim_start()))
    });
    let (side, rest) = found?;
    let is_in_number = |letter: char| letter.is_ascii_digit() || "+-−.,".contains(letter);
    let end = rest.find(|letter| !is_in_number(letter));
    let (number, unit) = rest.split_at(end.unwrap_or(rest.len()));
    let is_unit = |names: &str| names.split('|').any(|name| name == unit.trim());
    let (unit, _) = UNITS.into_iter().find(|(_, names)| is_unit(names))?;
    let unit = match WARM.iter().any(|word| text.starts_with(word)) {
        true if unit.is_empty() => "°C",
        true if unit != "°C" => return None,
        _ => unit,
    };
    Some((side, thousandths(number)?, unit))
}

/// Reads "21.5" and "21,5". Nobody knows whether "1,000" or "1.000" is one or a thousand,
/// but "0.125" is clear.
fn thousandths(text: &str) -> Option<i32> {
    let minus = text.strip_prefix(['-', '−']);
    let digits = minus.unwrap_or(text.strip_prefix('+').unwrap_or(text));
    let (whole, part) = match digits.split_once(['.', ',']) {
        Some((_, part)) if part.is_empty() || part.len() > 3 => return None,
        Some((whole, part)) if part.len() == 3 && whole != "0" => return None,
        Some(both) => both,
        None => (digits, ""),
    };
    let are_digits = |text: &str| text.bytes().all(|one| one.is_ascii_digit());
    if whole.is_empty() || !are_digits(whole) || !are_digits(part) {
        return None;
    }
    let mut all = String::from(whole);
    all += part;
    (part.len()..3).for_each(|_| all.push('0'));
    let all: i32 = all.parse().ok()?;
    Some(if minus.is_some() { -all } else { all })
}

/// How long something stays on, such as "10 minutes" or "1.5 h". A number alone means
/// minutes, because that is what the argument is called.
pub(super) fn seconds(text: &str) -> Option<u32> {
    let text = text.to_lowercase();
    if let "half an hour" | "half hour" | "a half hour" | "eine halbe stunde" = text.trim() {
        return Some(30 * 60);
    }
    if let Some(alone) = thousandths(text.trim()) {
        return whole_seconds(alone, 60);
    }
    // "10min" is two words as well.
    let mut words: Vec<String> = Vec::new();
    let mut was_digit = None;
    for letter in text.chars() {
        let is_digit = letter.is_ascii_digit() || ".,".contains(letter);
        if letter.is_whitespace() {
            was_digit = None;
            continue;
        }
        if was_digit != Some(is_digit) {
            words.push(String::new());
        }
        was_digit = Some(is_digit);
        words.last_mut()?.push(letter);
    }
    let mut words = words.iter().map(String::as_str);
    let mut all = 0_u32;
    while let Some(word) = words.next() {
        let count = match word {
            "and" | "und" if all > 0 => words.next()?,
            word => word,
        };
        let count = match count {
            "a" | "an" | "one" | "eine" => 1000,
            count => thousandths(count)?,
        };
        let unit = match words.next()?.trim_end_matches('.') {
            "s" | "sec" | "secs" | "second" | "seconds" | "sek" | "sekunde" | "sekunden" => 1,
            "m" | "min" | "mins" | "minute" | "minutes" | "minuten" => 60,
            "h" | "hr" | "hrs" | "hour" | "hours" | "std" | "stunde" | "stunden" => 60 * 60,
            _ => return None,
        };
        all = all.checked_add(whole_seconds(count, unit)?)?;
    }
    (1..=LONGEST).contains(&all).then_some(all)
}

fn whole_seconds(thousandths: i32, unit: u32) -> Option<u32> {
    let all = u32::try_from(thousandths).ok()?.checked_mul(unit)?;
    let is_whole = all.is_multiple_of(1000);
    let seconds = is_whole.then_some(all / 1000)?;
    (1..=LONGEST).contains(&seconds).then_some(seconds)
}
