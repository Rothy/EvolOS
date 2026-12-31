//! The time zones of the world: which time it is where, and the words for it.
#![no_std]

extern crate alloc;

#[cfg(test)]
mod changes;
mod sun;
mod table;

use alloc::{format, string::String, vec::Vec};

pub use table::ZONES;

pub const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const DAY: i64 = 24 * 60 * 60;

/// A time zone with the rules that hold today. It is not made for the past.
#[derive(Debug, PartialEq, Eq)]
pub struct Zone {
    /// The name in the IANA database, such as `Europe/Berlin`.
    pub name: &'static str,
    /// Countries and other places with this time, separated by commas.
    pub places: &'static str,
    /// Where its city is, in minutes of arc to the north and to the east. UTC has none.
    city_at: Option<(i16, i16)>,
    /// Minutes ahead of UTC outside of summer time.
    pub standard: i16,
    summer: Option<&'static Summer>,
    /// Offsets with the second they begin at. The rule holds after the last.
    exceptions: &'static [(i64, i16)],
}

#[derive(Debug, PartialEq, Eq)]
struct Summer {
    offset: i16,
    /// In standard time.
    start: Moment,
    /// In summer time.
    end: Moment,
}

/// A moment that comes every year, such as the last Sunday in March at 02:00.
#[derive(Debug, PartialEq, Eq)]
struct Moment {
    month: u8,
    /// The fifth week means the last one.
    week: u8,
    /// Sunday is 0.
    weekday: u8,
    /// Since midnight. It may lie on another day.
    minute: i16,
}

/// What a clock and a calendar on the wall show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub year: i32,
    /// January is 1.
    pub month: u8,
    pub day: u8,
    /// Monday is 0.
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// Ahead of UTC, with summer time.
    pub offset_minutes: i16,
}

/// The zone with exactly this IANA name.
pub fn find(name: &str) -> Option<&'static Zone> {
    ZONES.iter().find(|zone| zone.name == name)
}

/// Zones for the beginnings of words that somebody typed: cities first, then
/// countries and other places. Nothing typed finds all.
pub fn search(typed: &str) -> Vec<&'static Zone> {
    let typed = words(typed);
    let begins = |known: &[String]| {
        typed
            .iter()
            .all(|typed| known.iter().any(|word| word.starts_with(typed.as_str())))
    };
    let mut found: Vec<_> = ZONES
        .iter()
        .filter_map(|zone| {
            let city = words(&zone.city());
            let in_city = begins(&city);
            let known = [city, words(zone.places)].concat();
            let is_whole = typed.iter().all(|word| known.contains(word));
            begins(&known).then_some(((!in_city, !is_whole), zone))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, zone)| zone).collect()
}

/// The one zone that a complete name stands for: `Europe/Berlin`, "Berlin" or
/// "Berlin, Germany".
pub fn named(typed: &str) -> Option<&'static Zone> {
    find(typed.trim()).or_else(|| {
        let zone = *search(typed).first()?;
        let known = [words(&zone.city()), words(zone.places)].concat();
        let typed = words(typed);
        (!typed.is_empty() && typed.iter().all(|word| known.contains(word))).then_some(zone)
    })
}

/// Words in small letters without accents.
fn words(text: &str) -> Vec<String> {
    text.split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            word.chars()
                .flat_map(char::to_lowercase)
                .map(plain)
                .collect()
        })
        .collect()
}

fn plain(letter: char) -> char {
    match letter {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì'..='ï' | 'ī' | 'ı' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'ş' | 'š' | 'ș' => 's',
        'ť' | 'ț' => 't',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

impl Zone {
    /// The city that gives the zone its name.
    pub fn city(&self) -> String {
        let (_, city) = self.name.rsplit_once('/').unwrap_or(("", self.name));
        city.replace('_', " ")
    }

    /// Whether anybody knows when the sun rises and sets there.
    pub fn has_sun(&self) -> bool {
        self.city_at.is_some()
    }

    /// Whether a text contains the city or one of the places.
    pub fn is_in(&self, text: &str) -> bool {
        let text = words(text);
        let city = self.city();
        let mut names = self.places.split(',').chain([city.as_str()]).map(words);
        names.any(|name| !name.is_empty() && text.windows(name.len()).any(|part| part == name))
    }

    /// Such as `Berlin (UTC+1)`, always with standard time.
    pub fn label(&self) -> String {
        if self.name == "UTC" {
            return self.city();
        }
        let sign = if self.standard < 0 { '-' } else { '+' };
        let (hours, minutes) = (self.standard.abs() / 60, self.standard.abs() % 60);
        let city = self.city();
        if minutes == 0 {
            format!("{city} (UTC{sign}{hours})")
        } else {
            format!("{city} (UTC{sign}{hours}:{minutes:02})")
        }
    }

    /// The local time at a moment given in milliseconds since 1970 in UTC.
    pub fn local(&self, unix_ms: u64) -> Local {
        let time = (unix_ms / 1000) as i64;
        let offset_minutes = self.offset(time);
        let time = time + seconds(offset_minutes);
        let days = time.div_euclid(DAY);
        let second = time.rem_euclid(DAY);
        let (year, month, day) = date(days);
        Local {
            year: year as i32,
            month,
            day,
            weekday: (weekday(days) + 6) % 7,
            hour: (second / 3600) as u8,
            minute: (second / 60 % 60) as u8,
            second: (second % 60) as u8,
            offset_minutes,
        }
    }

    fn offset(&self, time: i64) -> i16 {
        if self.exceptions.last().is_some_and(|&(end, _)| time < end)
            && let Some((_, offset)) = self.exceptions.iter().rfind(|(start, _)| *start <= time)
        {
            return *offset;
        }
        let Some(summer) = self.summer else {
            return self.standard;
        };
        let (year, ..) = date((time + seconds(self.standard)).div_euclid(DAY));
        let start = summer.start.in_year(year) - seconds(self.standard);
        let end = summer.end.in_year(year) - seconds(summer.offset);
        let is_summer = if start < end {
            (start..end).contains(&time)
        } else {
            !(end..start).contains(&time)
        };
        if is_summer {
            summer.offset
        } else {
            self.standard
        }
    }
}

impl Moment {
    /// In seconds since 1970, on the clock of the place.
    fn in_year(&self, year: i64) -> i64 {
        let first = days(year, self.month);
        let next = match self.month {
            12 => days(year + 1, 1),
            month => days(year, month + 1),
        };
        let to_weekday = (self.weekday + 7 - weekday(first)) % 7;
        let mut day = first + i64::from(to_weekday) + 7 * (i64::from(self.week) - 1);
        while day >= next {
            day -= 7;
        }
        day * DAY + seconds(self.minute)
    }
}

impl Local {
    /// Such as `16:04`, or `16:04:09` with seconds.
    pub fn time(&self, with_seconds: bool) -> String {
        let Self {
            hour,
            minute,
            second,
            ..
        } = self;
        if with_seconds {
            format!("{hour:02}:{minute:02}:{second:02}")
        } else {
            format!("{hour:02}:{minute:02}")
        }
    }

    /// Such as `Thursday, 24 December 2026`.
    pub fn date(&self) -> String {
        let weekday = WEEKDAYS[usize::from(self.weekday) % 7];
        let month = MONTHS[usize::from(self.month.max(1) - 1) % 12];
        format!("{weekday}, {} {month} {}", self.day, self.year)
    }
}

fn seconds(minutes: i16) -> i64 {
    i64::from(minutes) * 60
}

/// Sunday is 0. The first day of 1970 was a Thursday.
fn weekday(days: i64) -> u8 {
    (days + 4).rem_euclid(7) as u8
}

/// Days from 1970 to the first of a month. A year begins in March here, so
/// that a leap day comes last.
fn days(year: i64, month: u8) -> i64 {
    let (year, month) = match month {
        1 | 2 => (year - 1, i64::from(month) + 9),
        _ => (year, i64::from(month) - 3),
    };
    let leap_days = year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    365 * year + leap_days + (153 * month + 2) / 5 - 719_468
}

/// Year, month and day, from days since 1970.
fn date(since_1970: i64) -> (i64, u8, u8) {
    let since_0 = since_1970 + 719_468;
    let era = since_0.div_euclid(146_097);
    let day = since_0.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next_year) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    (era * 400 + year + next_year, month as u8, day as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(name: &str) -> &'static Zone {
        find(name).unwrap()
    }

    fn found(typed: &str) -> Vec<&'static str> {
        search(typed).iter().map(|zone| zone.name).collect()
    }

    fn shown(name: &str, unix: u64) -> String {
        let local = zone(name).local(unix * 1000);
        format!("{} {}", local.date(), local.time(true))
    }

    /// The table of changes was made with another implementation, hour by hour.
    #[test]
    fn every_zone_matches_the_official_database_in_every_hour() {
        let mut compared = 0;
        let mut zones = Vec::new();
        for (names, found) in changes::CHANGES {
            for name in *names {
                zones.push(*name);
                let zone = zone(name);
                for (index, &(start, offset)) in found.iter().enumerate() {
                    let end = found.get(index + 1).map_or(changes::END, |next| next.0);
                    for time in (start..end).step_by(3600).chain([end - 1]) {
                        assert_eq!(zone.offset(time), offset, "{name} at {time}");
                        compared += 1;
                    }
                }
            }
        }
        zones.sort_unstable();
        let mut all: Vec<_> = ZONES.iter().map(|zone| zone.name).collect();
        all.sort_unstable();
        assert_eq!(zones, all);
        assert!(compared > ZONES.len() * 11 * 365 * 24);
    }

    #[test]
    fn a_local_time_has_all_its_parts() {
        assert_eq!(
            zone("Europe/Berlin").local(1_798_124_649_999),
            Local {
                year: 2026,
                month: 12,
                day: 24,
                weekday: 3,
                hour: 16,
                minute: 4,
                second: 9,
                offset_minutes: 60,
            }
        );
    }

    #[test]
    fn summer_time_starts_and_ends_at_the_right_second() {
        assert_eq!(
            shown("Europe/Berlin", 1_806_195_599),
            "Sunday, 28 March 2027 01:59:59"
        );
        assert_eq!(
            shown("Europe/Berlin", 1_806_195_600),
            "Sunday, 28 March 2027 03:00:00"
        );
        assert_eq!(
            shown("Europe/Berlin", 1_824_944_399),
            "Sunday, 31 October 2027 02:59:59"
        );
        assert_eq!(
            shown("Europe/Berlin", 1_824_944_400),
            "Sunday, 31 October 2027 02:00:00"
        );
    }

    #[test]
    fn dates_are_right_at_every_edge() {
        assert_eq!(shown("UTC", 0), "Thursday, 1 January 1970 00:00:00");
        assert_eq!(
            shown("Pacific/Pago_Pago", 0),
            "Wednesday, 31 December 1969 13:00:00"
        );
        assert_eq!(
            shown("UTC", 1_835_395_200),
            "Tuesday, 29 February 2028 00:00:00"
        );
        assert_eq!(shown("UTC", 4_107_542_400), "Monday, 1 March 2100 00:00:00");
        assert_eq!(
            shown("Pacific/Kiritimati", 1_798_711_200),
            "Friday, 1 January 2027 00:00:00"
        );
        for zone in &ZONES {
            zone.local(0);
            zone.local(u64::MAX);
        }
    }

    #[test]
    fn days_and_dates_fit_together_for_four_hundred_years() {
        let (mut last, mut month_start) = (date(0), 0);
        for day in 1..146_097 {
            let next = date(day);
            if next.2 == 1 {
                assert_eq!(days(next.0, next.1), day);
                assert!((28..=31).contains(&(day - month_start)));
                month_start = day;
            } else {
                assert_eq!(next, (last.0, last.1, last.2 + 1));
            }
            last = next;
        }
    }

    #[test]
    fn a_complete_name_stands_for_one_zone() {
        for (typed, name) in [
            ("Europe/Berlin", "Europe/Berlin"),
            ("berlin", "Europe/Berlin"),
            ("Berlin, Germany", "Europe/Berlin"),
            ("New York", "America/New_York"),
            ("Tokyo", "Asia/Tokyo"),
            ("UTC", "UTC"),
        ] {
            assert_eq!(named(typed).map(|zone| zone.name), Some(name), "{typed}");
        }
        for typed in ["", " ", "?", "Berl", "Atlantis", "New York and Berlin"] {
            assert_eq!(named(typed), None, "{typed}");
        }
    }

    #[test]
    fn a_text_can_contain_the_name_of_a_zone() {
        let (berlin, york) = (zone("Europe/Berlin"), zone("America/New_York"));
        for text in ["Set it to BERLIN!", "I am in Germany now"] {
            assert!(berlin.is_in(text) && !york.is_in(text), "{text}");
        }
        assert!(york.is_in("the time in New York"));
        for text in ["", "a new keyboard", "Berliner", "my clock is wrong"] {
            assert!(!berlin.is_in(text) && !york.is_in(text), "{text}");
        }
    }

    #[test]
    fn labels_tell_the_city_and_standard_time() {
        for (name, label) in [
            ("UTC", "UTC"),
            ("Europe/Berlin", "Berlin (UTC+1)"),
            ("Europe/Dublin", "Dublin (UTC+0)"),
            ("Asia/Kolkata", "Kolkata (UTC+5:30)"),
            ("America/New_York", "New York (UTC-5)"),
            ("America/St_Johns", "St Johns (UTC-3:30)"),
            ("America/Argentina/Buenos_Aires", "Buenos Aires (UTC-3)"),
            ("Pacific/Chatham", "Chatham (UTC+12:45)"),
        ] {
            assert_eq!(zone(name).label(), label);
        }
    }

    #[test]
    fn names_are_unique_and_fit_into_settings() {
        for (index, zone) in ZONES.iter().enumerate() {
            assert_eq!(find(zone.name), Some(zone));
            assert!(zone.name.len() <= 200);
            assert!(
                ZONES[..index]
                    .iter()
                    .all(|other| other.label() != zone.label())
            );
        }
        assert_eq!(find("europe/berlin"), None);
        assert_eq!(find("Europe/Atlantis"), None);
        assert_eq!(find(""), None);
    }

    #[test]
    fn people_find_a_zone_by_city_country_and_native_name() {
        for (typed, name) in [
            ("berlin", "Europe/Berlin"),
            ("Germany", "Europe/Berlin"),
            ("  münchen ", "Europe/Berlin"),
            ("MUNCHEN", "Europe/Berlin"),
            ("new y", "America/New_York"),
            ("York New", "America/New_York"),
            ("Sao Paulo", "America/Sao_Paulo"),
            ("são", "America/Sao_Paulo"),
            ("cote d'ivoire", "Africa/Abidjan"),
            ("Tokyo Japan", "Asia/Tokyo"),
            ("uk", "Europe/London"),
            ("ukr", "Europe/Kyiv"),
            ("bhutan", "Asia/Dhaka"),
        ] {
            assert_eq!(found(typed).first(), Some(&name), "{typed}");
        }
        assert_eq!(found("mexico")[0], "America/Mexico_City");
        assert!(found("mexico").contains(&"America/Tijuana"));
        assert!(found("united states").len() > 5);
    }

    #[test]
    fn strange_searches_do_no_harm() {
        assert_eq!(found("").len(), ZONES.len());
        assert_eq!(found(" ,;/ ").len(), ZONES.len());
        assert!(found("berlin tokyo").is_empty());
        assert!(found("\u{0}\u{202e}zz").is_empty());
        assert!(found(&"x".repeat(100_000)).is_empty());
    }

    #[test]
    fn every_place_can_be_typed_without_accents() {
        for zone in &ZONES {
            for word in words(zone.places) {
                assert!(word.is_ascii(), "{word} in {}", zone.name);
            }
        }
    }
}
