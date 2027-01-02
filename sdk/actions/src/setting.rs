//! What can be set, whoever does it: a button, a written sentence or a model. A new
//! setting comes into [`SETTINGS`], and all of them know it.

use alloc::{format, string::String, vec::Vec};
use serde_json::Value as Json;

use crate::{Choice, has_one_of, tree::may_be_order, words};

pub const CHANGE_SETTING: &str = "change_setting";
pub const UNDO: &str = "undo";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingId {
    Volume,
    Mute,
    Updates,
}

#[derive(Debug)]
pub struct Setting {
    pub id: SettingId,
    /// In a call.
    pub name: &'static str,
    /// Where it is, from the area to the name on the screen.
    pub path: &'static [&'static str],
    /// For a model.
    pub description: &'static str,
    pub range: Range,
    /// Who writes about it uses one of these words, or a longer one that begins with it.
    words: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    /// From 0 to 100, in steps of this size.
    Percent {
        step: u8,
    },
    Switch,
    /// One of these.
    Choice(&'static [Choice]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Percent(u8),
    On(bool),
    /// The place among the choices.
    Choice(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    To(Value),
    More,
    Less,
    /// From on to off, or back. For a button, which stays the same one after it was pressed.
    Flip,
}

const UPDATES: &[Choice] = &[
    Choice {
        value: "off",
        words: &[
            "off", "never", "no", "without", "stop", "aus", "nie", "keine", "ohne",
        ],
    },
    Choice {
        value: "manual",
        words: &["manual", "ask", "myself", "manuell", "frag"],
    },
    Choice {
        value: "automatic",
        words: &[
            "automatic",
            "auto",
            "yourself",
            "own",
            "automatisch",
            "allein",
        ],
    },
];

pub static SETTINGS: [Setting; 3] = [
    Setting {
        id: SettingId::Volume,
        name: "volume",
        path: &["Sound", "Volume"],
        description: "how loud this computer is, as a number from 0 to 100, or louder or quieter",
        range: Range::Percent { step: 10 },
        words: &[
            "volume",
            "loud",
            "louder",
            "quiet",
            "softer",
            "sound",
            "lautstärke",
            "laut",
            "lauter",
            "leise",
            "ton",
        ],
    },
    Setting {
        id: SettingId::Mute,
        name: "mute",
        path: &["Sound", "Mute"],
        description: "on is silence, off lets it play again",
        range: Range::Switch,
        words: &[
            "mute", "muted", "unmute", "silen", "sound", "stumm", "ton", "ruhe", "lautlos",
        ],
    },
    Setting {
        id: SettingId::Updates,
        name: "updates",
        path: &["Updates", "New versions"],
        description: "off never looks for new versions of EvolOS, manual when the user wants it, \
                      automatic installs them every day",
        range: Range::Choice(UPDATES),
        words: &["update", "version", "aktualisier"],
    },
];

impl SettingId {
    pub fn setting(self) -> &'static Setting {
        let mut all = SETTINGS.iter();
        all.find(|one| one.id == self).unwrap_or(&SETTINGS[0])
    }
}

impl Setting {
    /// Whether the text can be about it.
    pub fn is_meant_in(&self, text: &str) -> bool {
        has_one_of(&words(text), self.words)
    }
}

impl Range {
    fn holds(self, value: Value) -> bool {
        match (self, value) {
            (Range::Percent { .. }, Value::Percent(percent)) => percent <= 100,
            (Range::Switch, Value::On(_)) => true,
            (Range::Choice(all), Value::Choice(place)) => usize::from(place) < all.len(),
            (Range::Percent { .. } | Range::Switch | Range::Choice(_), _) => false,
        }
    }
}

impl Change {
    /// The value after it. None if the setting has no such value.
    pub fn from(self, id: SettingId, now: Value) -> Option<Value> {
        let range = id.setting().range;
        let next = match (self, range, now) {
            (Change::To(value), ..) => value,
            (Change::More, Range::Percent { step }, Value::Percent(percent)) => {
                Value::Percent(percent.saturating_add(step).min(100))
            }
            (Change::Less, Range::Percent { step }, Value::Percent(percent)) => {
                Value::Percent(percent.saturating_sub(step))
            }
            (Change::Flip, Range::Switch, Value::On(on)) => Value::On(!on),
            _ => return None,
        };
        range.holds(next).then_some(next)
    }

    /// Whether the user wrote this and not only something about the setting. Models make
    /// numbers up.
    pub fn is_written_in(self, id: SettingId, text: &str) -> bool {
        let words = words(text);
        let is_number = |percent: u8| words.iter().any(|word| number(word) == Some(percent));
        let is_named = |place: u8| match id.setting().range {
            Range::Choice(all) => {
                let is_this = |at: usize| at == usize::from(place);
                let named = (0..all.len()).filter(|&at| all[at].is_in(&words));
                // Two of them can mean anything.
                named.map(is_this).eq([true])
            }
            Range::Percent { .. } | Range::Switch => false,
        };
        // "Why is it so loud here?" wants an answer.
        may_be_order(text)
            && has_one_of(&words, id.setting().words)
            && match self {
                Change::To(Value::Percent(percent)) => is_number(percent),
                Change::To(Value::Choice(place)) => is_named(place),
                Change::To(Value::On(_)) | Change::More | Change::Less | Change::Flip => true,
            }
    }

    /// The same, and the text also says to what. "Louder" leaves that to whoever answers.
    pub fn is_exactly_in(self, id: SettingId, text: &str) -> bool {
        let says_what = match self {
            Change::To(Value::On(on)) => crate::says_state(on, text),
            Change::To(_) => true,
            Change::More | Change::Less | Change::Flip => false,
        };
        says_what && self.is_written_in(id, text)
    }
}

fn number(word: &str) -> Option<u8> {
    word.parse().ok().filter(|percent| *percent <= 100)
}

/// For the enumeration of a tool.
pub(crate) fn names() -> String {
    let names = SETTINGS.iter().map(|one| format!("\"{}\"", one.name));
    names.collect::<Vec<_>>().join(", ")
}

pub(crate) fn descriptions() -> String {
    let all = SETTINGS.iter();
    let all = all.map(|one| format!("{}: {}", one.name, one.description));
    all.collect::<Vec<_>>().join(". ")
}

/// What a model means with a name and a value. It writes numbers with and without quotes.
pub(crate) fn called(name: &str, value: Option<&Json>) -> Option<(SettingId, Change)> {
    let text = match value {
        Some(Json::String(text)) => text.to_lowercase(),
        Some(Json::Number(number)) => format!("{number}"),
        Some(Json::Bool(on)) => (if *on { "on" } else { "off" }).into(),
        _ => return None,
    };
    let text = text.trim_end_matches(['%', ' ']).trim();
    let setting = SETTINGS.iter().find(|one| one.name == name)?;
    let change = match (setting.range, text) {
        (Range::Percent { .. }, "louder" | "up" | "more" | "higher") => Change::More,
        (Range::Percent { .. }, "quieter" | "down" | "less" | "lower" | "softer") => Change::Less,
        (Range::Percent { .. }, text) => Change::To(Value::Percent(number(text)?)),
        (Range::Switch, "on" | "true" | "yes") => Change::To(Value::On(true)),
        (Range::Switch, "off" | "false" | "no") => Change::To(Value::On(false)),
        (Range::Switch, _) => return None,
        (Range::Choice(all), text) => {
            let place = all.iter().position(|one| one.value == text)?;
            Change::To(Value::Choice(place as u8))
        }
    };
    Some((setting.id, change))
}

impl Setting {
    /// What a call names this value, if it is one of a few.
    pub fn choice(&self, value: Value) -> Option<&'static str> {
        match (self.range, value) {
            (Range::Choice(all), Value::Choice(place)) => {
                all.get(usize::from(place)).map(|one| one.value)
            }
            _ => None,
        }
    }
}

/// What somebody can write without a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingWish {
    Change(SettingId, Change),
    Undo,
}

/// Understands "Turn the volume up" and "Mach bitte leiser", but no other text about sound.
pub fn setting_wish(text: &str) -> Option<SettingWish> {
    const SMALL: [&str; 34] = [
        "please", "the", "my", "it", "a", "bit", "little", "turn", "make", "set", "put", "to",
        "at", "percent", "this", "pc", "bitte", "mach", "mache", "stell", "stelle", "dreh",
        "drehe", "schalte", "schalt", "den", "die", "das", "es", "etwas", "mal", "auf", "prozent",
        "wieder",
    ];
    let all = words(text);
    let rest = all.iter().map(String::as_str);
    let rest: Vec<&str> = rest.filter(|word| !SMALL.contains(word)).collect();
    let volume = |change| Some(SettingWish::Change(SettingId::Volume, change));
    let mute = |on| {
        let change = Change::To(Value::On(on));
        Some(SettingWish::Change(SettingId::Mute, change))
    };
    let is_sound = |word: &str| matches!(word, "sound" | "music" | "ton" | "musik" | "audio");
    let updates = |place| {
        let change = Change::To(Value::Choice(place));
        Some(SettingWish::Change(SettingId::Updates, change))
    };
    let is_updates = |word: &str| matches!(word, "update" | "updates" | "aktualisierungen");
    let is_volume = |word: &str| matches!(word, "volume" | "lautstärke");
    match rest[..] {
        ["louder" | "lauter"] => volume(Change::More),
        ["quieter" | "softer" | "leiser"] => volume(Change::Less),
        [what, "louder" | "lauter"] if is_sound(what) => volume(Change::More),
        [what, "quieter" | "softer" | "leiser"] if is_sound(what) => volume(Change::Less),
        [what, "up" | "higher" | "höher"] | ["up", what] if is_volume(what) => {
            volume(Change::More)
        }
        [what, "down" | "lower" | "niedriger"] | ["down", what] if is_volume(what) => {
            volume(Change::Less)
        }
        [what, percent] if is_volume(what) => volume(Change::To(Value::Percent(number(percent)?))),
        ["mute" | "stumm" | "lautlos" | "stummschalten"] => mute(true),
        ["mute", what] | [what, "off" | "aus" | "stumm"] | ["off", what] if is_sound(what) => {
            mute(true)
        }
        ["unmute"] | ["stumm", "aus"] | ["mute", "off"] => mute(false),
        ["unmute", what] | [what, "on" | "an" | "ein"] | ["on", what] if is_sound(what) => {
            mute(false)
        }
        [what, "off" | "aus"]
        | ["off", what]
        | ["no" | "keine", what]
        | ["no", "automatic", what]
            if is_updates(what) =>
        {
            updates(0)
        }
        [what, "manual" | "manually" | "manuell"] | ["manual" | "manuelle", what]
            if is_updates(what) =>
        {
            updates(1)
        }
        [what, "automatic" | "automatically" | "automatisch"]
        | ["automatic" | "automatische", what]
            if is_updates(what) =>
        {
            updates(2)
        }
        ["undo"] | ["undo", "that"] | ["rückgängig"] | ["rückgängig", "machen"] => {
            Some(SettingWish::Undo)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Answer, Call, read};

    fn volume(percent: u8) -> Change {
        Change::To(Value::Percent(percent))
    }

    #[test]
    fn every_setting_has_its_own_name_and_is_found() {
        for setting in &SETTINGS {
            assert_eq!(setting.id.setting().name, setting.name);
            assert_eq!(setting.path.len(), 2, "an area and a name");
            assert!(setting.is_meant_in(setting.name));
            let same = SETTINGS.iter().filter(|one| one.name == setting.name);
            assert_eq!(same.count(), 1);
        }
    }

    #[test]
    fn a_model_writes_values_in_many_ways() {
        for (setting, value, expected) in [
            ("volume", "30", Some((SettingId::Volume, volume(30)))),
            ("volume", "\"30\"", Some((SettingId::Volume, volume(30)))),
            ("volume", "\"30 %\"", Some((SettingId::Volume, volume(30)))),
            (
                "volume",
                "\"Louder\"",
                Some((SettingId::Volume, Change::More)),
            ),
            (
                "volume",
                "\"quieter\"",
                Some((SettingId::Volume, Change::Less)),
            ),
            ("volume", "130", None),
            ("volume", "-5", None),
            ("volume", "\"on\"", None),
            ("volume", "null", None),
            (
                "mute",
                "true",
                Some((SettingId::Mute, Change::To(Value::On(true)))),
            ),
            (
                "mute",
                "\"off\"",
                Some((SettingId::Mute, Change::To(Value::On(false)))),
            ),
            ("mute", "50", None),
            (
                "updates",
                "\"Automatic\"",
                Some((SettingId::Updates, Change::To(Value::Choice(2)))),
            ),
            ("updates", "\"weekly\"", None),
            ("updates", "true", None),
            ("brightness", "50", None),
        ] {
            let arguments = format!(r#"{{"setting": "{setting}", "value": {value}}}"#);
            let answer = format!(r#"{{"name": "{CHANGE_SETTING}", "arguments": {arguments}}}"#);
            let expected = expected.map_or(Answer::Unusable, |(id, change)| {
                Answer::Call(Call::Set(id, change))
            });
            assert_eq!(read(&answer), expected, "{answer}");
        }
    }

    #[test]
    fn a_change_stays_in_its_range() {
        let now = Value::Percent(95);
        let after = |change: Change| change.from(SettingId::Volume, now);
        assert_eq!(after(Change::More), Some(Value::Percent(100)));
        assert_eq!(after(Change::Less), Some(Value::Percent(85)));
        assert_eq!(after(volume(101)), None);
        assert_eq!(after(Change::To(Value::On(true))), None);
        let mute = |change: Change| change.from(SettingId::Mute, Value::On(false));
        assert_eq!(mute(Change::To(Value::On(true))), Some(Value::On(true)));
        assert_eq!(mute(Change::Flip), Some(Value::On(true)));
        assert_eq!(mute(Change::More), None);
        assert_eq!(after(Change::Flip), None);
        let updates = |change: Change| change.from(SettingId::Updates, Value::Choice(0));
        assert_eq!(
            updates(Change::To(Value::Choice(2))),
            Some(Value::Choice(2))
        );
        for change in [Change::To(Value::Choice(3)), Change::More, Change::Flip] {
            assert_eq!(updates(change), None);
        }
    }

    #[test]
    fn a_number_counts_only_if_the_user_wrote_it() {
        let is_written = |change: Change, text| change.is_written_in(SettingId::Volume, text);
        let is_exact = |change: Change, text| change.is_exactly_in(SettingId::Volume, text);
        assert!(is_exact(Change::To(Value::Percent(30)), "volume 30"));
        assert!(!is_exact(Change::To(Value::Percent(100)), "volume 30"));
        assert!(!is_exact(Change::More, "make the volume louder"));
        assert!(is_written(volume(30), "Set the volume to 30%"));
        assert!(!is_written(volume(40), "Set the volume to 30"));
        assert!(!is_written(volume(30), "Give me 30 ideas"));
        assert!(is_written(Change::More, "Kannst du es lauter machen?"));
        assert!(!is_written(Change::More, "Tell me a story"));
        assert!(!is_written(Change::More, "Warum sind Flugzeuge so laut?"));
        let updates =
            |place, text| Change::To(Value::Choice(place)).is_written_in(SettingId::Updates, text);
        assert!(updates(0, "Never look for updates again"));
        assert!(updates(2, "Installier Updates bitte automatisch"));
        assert!(!updates(2, "Never look for updates again"));
        assert!(!updates(0, "I am bored of these updates"));
        assert!(!updates(2, "No automatic updates"), "it names two of them");
    }

    #[test]
    fn simple_sentences_need_no_model() {
        let change = |id, change| Some(SettingWish::Change(id, change));
        for (texts, expected) in [
            (
                &[
                    "Louder",
                    "Make it a bit louder, please!",
                    "Turn up the volume",
                    "volume up",
                ][..],
                change(SettingId::Volume, Change::More),
            ),
            (
                &["Mach bitte lauter", "Musik lauter", "Stell den Ton lauter"],
                change(SettingId::Volume, Change::More),
            ),
            (
                &[
                    "quieter",
                    "turn the volume down",
                    "Mach mal leiser",
                    "Lautstärke niedriger",
                ],
                change(SettingId::Volume, Change::Less),
            ),
            (
                &[
                    "volume 30",
                    "Set the volume to 30%",
                    "Lautstärke auf 30 Prozent",
                ],
                change(SettingId::Volume, volume(30)),
            ),
            (
                &[
                    "mute",
                    "Mute the sound",
                    "sound off",
                    "Mach den Ton aus",
                    "stumm",
                ],
                change(SettingId::Mute, Change::To(Value::On(true))),
            ),
            (
                &["unmute", "Turn the sound on", "Schalte den Ton wieder an"],
                change(SettingId::Mute, Change::To(Value::On(false))),
            ),
            (
                &["Turn off updates", "Updates aus", "no updates, please"],
                change(SettingId::Updates, Change::To(Value::Choice(0))),
            ),
            (
                &["automatic updates", "Stell Updates auf automatisch"],
                change(SettingId::Updates, Change::To(Value::Choice(2))),
            ),
            (
                &["Undo", "undo that", "Mach das rückgängig"],
                Some(SettingWish::Undo),
            ),
            (
                &[
                    "volume",
                    "updates",
                    "sound",
                    "volume 300",
                    "What is the volume of a ball?",
                    "Do not make it louder",
                    "Why is it louder at night?",
                    "Make a volume calculator",
                    "music",
                    "it",
                ],
                None,
            ),
        ] {
            for text in texts {
                assert_eq!(setting_wish(text), expected, "{text}");
            }
        }
    }
}
