//! Whether a text speaks of another time than now. It is careful: whoever wants something
//! later must not get it at once, and a hint too many costs one click.

use super::{parts, plain::has};
use crate::words;

const ENGLISH: &str = "later soon shortly eventually after afterwards before until till when \
    whenever once if while unless then every each daily weekly today tomorrow tommorow tomorow \
    tonight morning mornings noon midday afternoon evening evenings night nights midnight dawn \
    dusk dark darkness day days week weeks weekend weekends workday workdays weekday weekdays \
    month months year years moment bit half quarter oclock clock pm minute minutes hour hours \
    seconds timer delay delayed wait bedtime automatically automatic january february april june \
    july august september october november december";

/// "Morgen" and "Sonntag" also as people bend them.
const GERMAN: &str = "später bald gleich nachher danach dann vorher nach bis wenn sobald falls \
    solange sonst jeden jede jeder täglich wöchentlich heute morgen übermorgen morgens früh \
    vormittag vormittags mittag mittags nachmittag nachmittags abend abends nacht nachts \
    mitternacht dunkel dunkelheit tag tage tagen woche wochen wochenende wochenenden werktag \
    werktags werktagen monat monate monaten jahr jahre jahren moment halb halbe halben viertel \
    dreiviertel uhr minute minuten stunde stunden viertelstunde dreiviertelstunde sekunde sekunden schlafengehen feierabend \
    automatisch januar februar märz mai juni juli oktober dezember";

/// After one of these, a number is a time.
const LEADS: &str = "at by from since to past in around about um gegen ab von seit vor zu kurz";
const NUMBERS: &str = "one two three four five six seven eight nine ten eleven twelve eins zwei drei vier fünf sechs sieben acht neun zehn elf zwölf";
/// Behind a number.
const UNITS: &str = "am pm h hr hrs min mins s sec secs second std sek";
const SHORT_DAYS: &str = "mon tue wed thu fri sat sun";
const TOGETHER: [&str; 6] = [
    "by itself",
    "by themselves",
    "von selbst",
    "von allein",
    "a second",
    "one second",
];

/// These name one day, and these say that it happens again and again.
const ONE_DAY: &str = "today tomorrow tommorow tomorow tonight heute morgen übermorgen";
const AGAIN: &str = "every each always daily weekly days weekdays workdays weekends whenever \
    jeden jede jedes jeder immer täglich wöchentlich werktags sobald morgens abends";
const SPANS: &str = "second seconds minute minutes min mins hour hours day days week weeks \
    sekunde sekunden minute minuten stunde stunden viertelstunde \
    dreiviertelstunde tag tagen woche wochen";
/// Between "in" and one of these, at most so many words stand, as in "in half an hour".
const IN_BETWEEN: usize = 3;

/// Whether somebody wants something a single time, such as "in 10 minutes" or "tomorrow".
pub fn is_only_once(text: &str) -> bool {
    let all = words(text);
    let has_any = |some: &str| all.iter().any(|word| has(some, word));
    if has_any(AGAIN) {
        return false;
    }
    let mut from_now = all.windows(2).enumerate().filter(|(_, two)| {
        let is_amount = |word: &str| {
            word.starts_with(|one: char| one.is_ascii_digit())
                || has(NUMBERS, word)
                || has("a an half einer einem ein halben", word)
        };
        two[0] == "in" && is_amount(&two[1])
    });
    has_any(ONE_DAY)
        || from_now.any(|(at, _)| {
            let behind = all[at + 2..].iter().take(IN_BETWEEN);
            behind.into_iter().any(|word| has(SPANS, word))
                || has(
                    SPANS,
                    all[at + 1].trim_start_matches(|one: char| one.is_ascii_digit()),
                )
        })
}

/// Whether something in a text can mean that it is not about now. Places such as "in the
/// living room" and "umschalten" are no times.
pub fn may_be_later(text: &str) -> bool {
    let all = words(text);
    let whole = all.join(" ");
    let is_time = |word: &str| {
        let is_day = word.chars().count() > 5 && parts::days(word).is_some();
        is_day
            || [ENGLISH, GERMAN, SHORT_DAYS]
                .iter()
                .any(|some| has(some, word))
    };
    let begins_with_digit = |word: &str| word.starts_with(|one: char| one.is_ascii_digit());
    let is_number = |word: &str| begins_with_digit(word) || has(NUMBERS, word);
    // "7pm" and "10min" are one word, and "22.30" or "22:30" say it without any other.
    let is_with_unit = |word: &str| {
        let unit = word.trim_start_matches(|one: char| one.is_ascii_digit() || one == '.');
        begins_with_digit(word) && (has(UNITS, unit) || is_time(unit))
    };
    let has_minutes = text.split_whitespace().any(|word| {
        let mut parts = word.split([':', '.']);
        let is_hour = parts.next().is_some_and(|one| {
            let digits = one.trim_start_matches(|one: char| !one.is_ascii_digit());
            (1..=2).contains(&digits.len()) && digits.bytes().all(|one| one.is_ascii_digit())
        });
        let is_minute = |part: &str| {
            let digits = part.bytes().take_while(u8::is_ascii_digit);
            digits.count() == 2
        };
        is_hour && parts.next().is_some_and(is_minute)
    });
    parts::is_about_the_sun(text)
        || has_minutes
        || TOGETHER.iter().any(|part| whole.contains(part))
        || all.iter().any(|word| is_time(word) || is_with_unit(word))
        || all.windows(2).any(|two| {
            let (first, second) = (two[0].as_str(), two[1].as_str());
            has(LEADS, first) && is_number(second) || is_number(first) && has(UNITS, second)
        })
}
