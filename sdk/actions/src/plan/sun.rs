//! Reads sunrise and sunset, such as "at sunset", "30 minutes before sunrise" or "wenn die
//! Sonne untergeht". Dusk and dawn are another time, so those are for a model.

use evolos_protocol::MOST_FROM_SUN;

use super::{
    parts::has,
    plain::{Word, joined},
    single::{DayPart, from_now},
};

const SUNSET: &str = "sunset sundown sonnenuntergang";
const SUNRISE: &str = "sunrise sunup sonnenaufgang";
const AT: &str = "at bei beim zum";
const BEFORE: &str = "before vor";
const AFTER: &str = "after nach";
/// Between "before" and "sunset".
const THE: &str = "the dem";
/// In front of the minutes, these say how long something lasts or when it ends.
const NO_START: &str = "for für from von until till bis between zwischen in um";
/// The most words in front of "sunset": "an hour and a half before the".
const MOST_WORDS: usize = 7;

const SETS: &str = "the sun sets|the sun goes down|the sun is setting|the sun has set|\
    die sonne untergeht|die sonne unter geht|die sonne untergegangen ist";
const RISES: &str = "the sun rises|the sun comes up|the sun goes up|the sun is rising|\
    the sun has risen|die sonne aufgeht|die sonne auf geht|die sonne aufgegangen ist";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BySun {
    pub sets: bool,
    /// Minutes, as in [`evolos_protocol::PlanStart::Sun`].
    pub after: i16,
}

impl BySun {
    /// Nobody means a sunset in the morning.
    pub fn fits(self, part: DayPart) -> bool {
        self.sets != (part == DayPart::Morning)
    }
}

/// Without "sunset" at the end, it is about something else.
fn event(word: &str) -> Option<bool> {
    let sets = has(SUNSET, word);
    (sets || has(SUNRISE, word)).then_some(sets)
}

/// "Sunset", "at sunset" or "half an hour before the sunset".
pub(super) fn by_sun(text: &str) -> Option<BySun> {
    let text = text.to_lowercase();
    let (lead, last) = text.trim().rsplit_once(' ').unwrap_or(("", text.trim()));
    let sets = event(last)?;
    let (lead, the) = lead.rsplit_once(' ').unwrap_or(("", lead));
    let whole = match (lead, the) {
        (lead, the) if has(THE, the) => lead.into(),
        ("", word) => word.into(),
        (lead, word) => alloc::format!("{lead} {word}"),
    };
    if whole.is_empty() || has(AT, &whole) {
        return Some(BySun { sets, after: 0 });
    }
    let (long, side) = whole.rsplit_once(' ')?;
    let is_before = has(BEFORE, side);
    if !is_before && !has(AFTER, side) {
        return None;
    }
    let minutes = from_now(long).filter(|minutes| *minutes <= MOST_FROM_SUN.into())?;
    let minutes = i16::try_from(minutes).ok()?;
    let after = if is_before { -minutes } else { minutes };
    Some(BySun { sets, after })
}

/// Behind "when": "the sun sets".
pub(super) fn sun_does(text: &str) -> Option<BySun> {
    let is_in = |all: &str| all.split('|').any(|one| one == text);
    let sets = is_in(SETS);
    (sets || is_in(RISES)).then_some(BySun { sets, after: 0 })
}

/// Takes it out of a sentence. "Sunset" alone says too little there, as somebody can mean
/// "until sunset".
pub(super) fn take_sun(words: &mut [Word]) -> Option<BySun> {
    let last = words.iter().position(|word| event(&word.text).is_some())?;
    for start in last.saturating_sub(MOST_WORDS)..last {
        let before = start
            .checked_sub(1)
            .map_or("", |at| words[at].text.as_str());
        let is_free = words[start..=last].iter().all(|word| !word.is_used);
        if !is_free || has(NO_START, before) {
            continue;
        }
        if let Some(found) = by_sun(&joined(&words[start..=last])) {
            words[start..=last]
                .iter_mut()
                .for_each(|word| word.is_used = true);
            return Some(found);
        }
    }
    None
}
