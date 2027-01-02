//! What a person wants to see of the rooms, such as "only the lamps, and larger". The names
//! are the words of the person. Whoever knows the things finds out which ones are meant.
//! See docs/adr/0052-automation.md#the-view-builds-itself

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_protocol::RoomPart;
use serde_json::Value;

use crate::{Action, Choice, Kind, Parameter, written};

pub(crate) const CHANGE_ROOMS: &str = "change_rooms";

/// In letters. Whoever writes more says more than this.
const LONGEST: usize = 200;
/// Words of one name.
const MOST_WORDS: usize = 6;

/// What changes in the view. Everything else stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomsWish {
    /// Shows everything before the rest counts.
    pub starts_over: bool,
    /// The name of a view that the person kept, or else what they want to see.
    pub shows: Vec<String>,
    /// Nothing else. It takes the place of all that was said before.
    pub only: Vec<String>,
    pub without: Vec<String>,
    /// This as well.
    pub also: Vec<String>,
    /// So many steps.
    pub larger: i8,
    pub keeps: Option<Keeps>,
    /// Asks on which EvolOS the view is shown, and how. Only a person decides that.
    pub where_shown: bool,
}

/// What a person wants to have for later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keeps {
    /// The view as it is now. Without a name, EvolOS finds one.
    Now(Option<String>),
    /// Another name for the same view.
    Name(String),
    /// Not any more. It can be another view than the open one, then `shows` has its name.
    NoLonger,
}

/// What people call everything of one kind, in small letters.
const KINDS: &[(&str, RoomPart)] = &[
    (
        "lamp|lamps|light|lights|lampe|lampen|licht|lichter|leuchten|beleuchtung",
        RoomPart::Lamps,
    ),
    ("window|windows|fenster", RoomPart::Windows),
    ("door|doors|tür|türen|tuer|tueren", RoomPart::Doors),
    (
        "other things|other outputs|others|andere dinge|andere ausgänge|anderes|sonstiges",
        RoomPart::Others,
    ),
    (
        "values|measured values|measurements|werte|messwerte",
        RoomPart::Values,
    ),
    (
        "temperature|temperatures|temperatur|temperaturen",
        RoomPart::Temperatures,
    ),
];

/// The kind of things that somebody means with these words.
pub fn room_kind(words: &str) -> Option<RoomPart> {
    let words = words.to_lowercase();
    let mut kinds = KINDS.iter();
    let kind = kinds.find(|(names, _)| names.split('|').any(|name| name == words));
    kind.map(|(_, kind)| kind.clone())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Shows,
    Only,
    Without,
    Also,
}

const MODES: &[(&str, Mode)] = &[
    ("show zeig zeige open öffne", Mode::Shows),
    ("only just nur", Mode::Only),
    (
        "without hide except but-not ohne außer ausser verstecke verberge",
        Mode::Without,
    ),
    ("also add plus auch zusätzlich", Mode::Also),
];
/// Behind a name: "the doors too", "die Türen weg".
const BEHIND: &[(&str, Mode)] = &[
    ("too also auch dazu", Mode::Also),
    ("away weg raus ausblenden", Mode::Without),
];
const AND: &str = "and und but aber";
const ARTICLES: &str =
    "the my our a der die das den dem ein eine mein meine meinen unser unsere unseren";
/// They say nothing by themselves, but can be a part of a name.
const POLITE: &str = "please bitte now jetzt again wieder";
const TO_ME: &str = "me us mir uns";
const ALL: &str = "everything all alles alle";
const LARGER: &str = "larger bigger größer groesser";
const SMALLER: &str = "smaller kleiner";
/// Around [`LARGER`], such as "make it a bit larger".
const AROUND_SIZE: &str = "make it them everything this that the view a bit little much even still \
    mach mache es sie das alles die ansicht ein bisschen wenig etwas viel noch";
const KEEPS: &str = "keep save store remember behalte behalt speichere speicher sichere merke merk";
const FORGETS: &str = "remove delete forget entferne lösche vergiss";
const NAMES: &str = "call name rename nenne nenn benenne";
/// Behind these: "save this view".
const THIS: &str = "it this that the view das es die diese dieses sie ansicht so dir";
const AS: &str = "as als unter under";
const KIOSK: &str = "kiosk kioskmode kiosk-mode kioskmodus kiosk-modus";
const MODE: &str = "mode modus view ansicht";
/// Around [`KIOSK`], such as "show this view in kiosk mode" or "start the kiosk mode".
const BEFORE_KIOSK: &str = "in im as als the den a einen ein einem into to for zum zur";
const KIOSK_ALONE: &str = "show zeig zeige start starte begin open öffne make mach mache use nutze \
    put it this that the view das es die diese dieses sie ansicht";

fn has(all: &str, word: &str) -> bool {
    all.split_whitespace().any(|one| one == word)
}

fn mode_of(modes: &[(&str, Mode)], word: &str) -> Option<Mode> {
    let mut modes = modes.iter();
    modes
        .find(|(words, _)| has(words, word))
        .map(|(_, mode)| *mode)
}

/// A part of a sentence, as the person wrote it and in small letters.
struct Words<'a> {
    written: Vec<&'a str>,
    small: Vec<String>,
}

impl<'a> Words<'a> {
    fn new(text: &'a str) -> Words<'a> {
        let written: Vec<&str> = text.split_whitespace().collect();
        let small = written.iter().map(|word| word.to_lowercase()).collect();
        Words { written, small }
    }

    /// The name from here on, as the person wrote it.
    fn name(&self, from: usize) -> Option<String> {
        let first = (from..self.small.len()).find(|&at| !has(ARTICLES, &self.small[at]))?;
        let name = &self.written[first..];
        (name.len() <= MOST_WORDS).then(|| name.join(" "))
    }

    fn after(&self, from: usize, words: &str) -> usize {
        let rest = self.small[from..].iter();
        from + rest.take_while(|word| has(words, word)).count()
    }

    /// "Make it a bit larger", or "larger larger" for two steps.
    fn size(&self) -> Option<i8> {
        let mut steps: Option<i8> = None;
        for word in &self.small {
            let step = match word {
                word if has(LARGER, word) => 1,
                word if has(SMALLER, word) => -1,
                word if has(AROUND_SIZE, word) || has(POLITE, word) => continue,
                _ => return None,
            };
            steps = Some(steps.unwrap_or_default().saturating_add(step));
        }
        steps
    }

    /// What is left of "the kitchen in kiosk mode" without the last words, if these are there.
    fn before_kiosk(&self) -> Option<Words<'a>> {
        let mut rest = self.small.len();
        let mut skip = |words: &str| {
            let before = self.small[..rest].iter().rev();
            rest -= before.take_while(|word| has(words, word)).count();
            rest
        };
        skip(POLITE);
        let end = skip(MODE);
        if skip(KIOSK) == end {
            return None;
        }
        let end = skip(BEFORE_KIOSK);
        let is_alone = |word: &String| has(KIOSK_ALONE, word) || has(POLITE, word);
        let end = match self.small[..end].iter().all(is_alone) {
            true => 0,
            false => end,
        };
        Some(Words {
            written: self.written[..end].to_vec(),
            small: self.small[..end].to_vec(),
        })
    }

    /// "Save this view as Hall" or "call it Hall".
    fn keeps(&self) -> Option<Keeps> {
        let first = self.small.first()?;
        if has(KEEPS, first) {
            let next = self.after(1, THIS);
            // "Speichere das ab", and "Merke dir die Lampen" is something else.
            let next = self.after(next, "ab");
            return match self.small.get(next) {
                None => Some(Keeps::Now(None)),
                Some(word) if has(AS, word) => Some(Keeps::Now(Some(self.name(next + 1)?))),
                Some(_) => None,
            };
        }
        if has(NAMES, first) {
            let next = self.after(1, THIS);
            let is_this = next > 1;
            let next = self.after(next, "as to in um");
            return is_this.then(|| self.name(next).map(Keeps::Name)).flatten();
        }
        None
    }
}

/// Takes the sentence apart while it reads on.
struct Reader {
    wish: RoomsWish,
    mode: Mode,
    /// Somebody said what to do with the names, and not only the names.
    is_said: bool,
    name: Vec<String>,
}

impl Reader {
    fn list(&mut self) -> &mut Vec<String> {
        match self.mode {
            Mode::Shows => &mut self.wish.shows,
            Mode::Only => &mut self.wish.only,
            Mode::Without => &mut self.wish.without,
            Mode::Also => &mut self.wish.also,
        }
    }

    /// The name is over. `None` if it is too long for one.
    fn end_name(&mut self) -> Option<()> {
        let name = core::mem::take(&mut self.name);
        if name.len() > MOST_WORDS {
            return None;
        }
        if !name.is_empty() {
            self.list().push(name.join(" "));
        }
        Some(())
    }

    fn part(&mut self, words: &Words) -> Option<()> {
        let mut behind = None;
        let mut count = words.small.len();
        while count > 0 && has(POLITE, &words.small[count - 1]) {
            count -= 1;
        }
        // "Blende die Türen aus".
        let hides = words.small[0].starts_with("blende") && words.small[count - 1] == "aus";
        if hides {
            behind = Some(Mode::Without);
            count -= 1;
        } else if count > 1
            && let Some(mode) = mode_of(BEHIND, &words.small[count - 1])
        {
            behind = Some(mode);
            count -= 1;
        }
        if let Some(mode) = behind {
            (self.mode, self.is_said) = (mode, true);
        }
        for at in usize::from(hides)..count {
            let word = words.small[at].as_str();
            let begins = self.name.is_empty();
            if let Some(mode) = mode_of(MODES, word).filter(|_| behind.is_none()) {
                self.end_name()?;
                // "Show only the lamps".
                let is_more = mode != Mode::Shows;
                if is_more || !self.is_said {
                    (self.mode, self.is_said) = (mode, self.is_said || is_more);
                }
            } else if has(AND, word) {
                self.end_name()?;
            } else if begins && (has(ARTICLES, word) || has(POLITE, word) || has(TO_ME, word)) {
            } else if begins && has(ALL, word) && self.mode == Mode::Shows {
                self.wish.starts_over = true;
            } else if has("in im", word) {
                // "The lamps in the kitchen" are those that are in both lists. What is left
                // out would be both of them.
                if begins || !matches!(self.mode, Mode::Shows | Mode::Only) {
                    return None;
                }
                self.end_name()?;
            } else {
                self.name.push(words.written[at].to_string());
            }
        }
        self.end_name()
    }
}

/// What a sentence wants to see of the rooms, if the page with them is open. Whether there is
/// something with these names is for others to find out.
pub fn wanted_rooms(text: &str) -> Option<RoomsWish> {
    let text = text.trim().trim_end_matches(['.', '!']);
    let is_one = !text.contains(['?', '!', ';', ':', '"', '\n', '\r']) && !text.contains(". ");
    if !is_one || text.chars().count() > LONGEST {
        return None;
    }
    let mut reader = Reader {
        wish: RoomsWish::default(),
        mode: Mode::Shows,
        is_said: false,
        name: Vec::new(),
    };
    for part in text.split(',') {
        // What says nothing about names stands alone: "only the lamps and larger".
        let whole = Words::new(part);
        let ends = whole.small.iter().enumerate();
        let ends = ends.filter(|(_, word)| has(AND, word)).map(|(at, _)| at);
        let mut start = 0;
        for end in ends.chain([whole.small.len()]) {
            let mut words = Words {
                written: whole.written[start..end].to_vec(),
                small: whole.small[start..end].to_vec(),
            };
            start = end + 1;
            if let Some(rest) = words.before_kiosk() {
                reader.wish.where_shown = true;
                words = rest;
            }
            if words.small.is_empty() {
                continue;
            }
            if reader.wish.keeps.is_some() {
                // A name can have an "and", and this is no place to guess.
                return None;
            }
            if let Some(step) = words.size() {
                reader.wish.larger = reader.wish.larger.saturating_add(step);
            } else if has(FORGETS, &words.small[0]) {
                reader.wish.keeps = Some(Keeps::NoLonger);
                let next = words.after(1, THIS);
                if next < words.small.len() {
                    reader.wish.shows.push(words.name(next)?);
                }
            } else if has(KEEPS, &words.small[0]) || has(NAMES, &words.small[0]) {
                reader.wish.keeps = Some(words.keeps()?);
            } else {
                reader.part(&words)?;
            }
        }
    }
    let wish = reader.wish;
    if wish.where_shown && wish.keeps == Some(Keeps::NoLonger) {
        return None;
    }
    (wish != RoomsWish::default()).then_some(wish)
}

const SIZES: &[Choice] = &[
    Choice {
        value: "larger",
        words: &["larger", "bigger"],
    },
    Choice {
        value: "smaller",
        words: &["smaller"],
    },
];

const YES: &[Choice] = &[Choice {
    value: "yes",
    words: &["yes", "true"],
}];

const ROOMS: Action = Action {
    name: CHANGE_ROOMS,
    description: "Changes what the open view of the rooms shows, or how large. Leave out what \
                  stays as it is",
    parameters: &[
        Parameter {
            name: "only",
            description: "All that it should show, with commas: rooms, names of things, lamps, \
                          windows, doors, other things, values, temperatures. With rooms and \
                          others, those in these rooms. everything for all",
            kind: Kind::Loose,
            required: false,
        },
        Parameter {
            name: "without",
            description: "What it should leave out, in the same way",
            kind: Kind::Loose,
            required: false,
        },
        Parameter {
            name: "size",
            description: "One step",
            kind: Kind::Choice(SIZES),
            required: false,
        },
        Parameter {
            name: "open",
            description: "The name of a view that the user kept",
            kind: Kind::Text,
            required: false,
        },
        Parameter {
            name: "keep_as",
            description: "Only if the user wants to keep the view: its name",
            kind: Kind::Text,
            required: false,
        },
        Parameter {
            name: "remove",
            description: "Only if the user does not want to keep the view any more",
            kind: Kind::Choice(YES),
            required: false,
        },
        Parameter {
            name: "kiosk",
            description: "Only for kiosk mode, or to show the view on a screen: opens the page \
                          where the user sets it",
            kind: Kind::Choice(YES),
            required: false,
        },
    ],
};

pub const ROOMS_ACTIONS: [Action; 1] = [ROOMS];

/// What a model has to know before a question at the open page with the rooms.
pub fn about_rooms() -> String {
    format!(
        "For the open view of the rooms you have this function as well:\n{}\nUse only names \
         that are there.\n",
        ROOMS.describe()
    )
}

/// What a model wants to change in the view of the rooms. `None` if it is something else, or
/// if nothing would change.
pub fn rooms_wish(answer: &str) -> Option<RoomsWish> {
    let written = written(answer)??;
    if written.name != CHANGE_ROOMS {
        return None;
    }
    let list = |name: &str| names(written.arguments.get(name));
    let mut wish = RoomsWish {
        only: list("only")?,
        without: list("without")?,
        ..RoomsWish::default()
    };
    let is_all = |name: &String| has(ALL, &name.to_lowercase());
    if wish.only.iter().any(is_all) {
        wish.starts_over = true;
        wish.only.clear();
    }
    let small = |name: &str| written.argument(name).map(str::to_lowercase);
    wish.larger = match small("size").as_deref() {
        None => 0,
        Some(size) if has(LARGER, size) => 1,
        Some(size) if has(SMALLER, size) => -1,
        Some(_) => return None,
    };
    let name = |name: &str| written.argument(name).map(|name| name.trim().to_string());
    wish.shows.extend(name("open"));
    wish.keeps = name("keep_as").map(|name| Keeps::Now(Some(name)));
    let is_yes = |name: &str| small(name).is_some_and(|text| has("yes true", &text));
    if is_yes("remove") {
        wish.keeps = Some(Keeps::NoLonger);
    } else {
        wish.where_shown = is_yes("kiosk");
    }
    (wish != RoomsWish::default()).then_some(wish)
}

/// Models write a list, or a text with commas.
fn names(value: Option<&Value>) -> Option<Vec<String>> {
    let clean = |text: &str| {
        let words = Words::new(text);
        words.name(0).unwrap_or_default()
    };
    let names: Vec<String> = match value {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(Value::String(text)) => text.split(',').map(clean).collect(),
        Some(Value::Array(all)) => {
            let all = all.iter().map(|one| one.as_str().map(clean));
            all.collect::<Option<_>>()?
        }
        Some(_) => return None,
    };
    Some(names.into_iter().filter(|name| !name.is_empty()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ACTIONS, Answer, Call, Consent, read};

    fn all(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn only(names: &[&str]) -> RoomsWish {
        RoomsWish {
            only: all(names),
            ..RoomsWish::default()
        }
    }

    fn shows(names: &[&str]) -> RoomsWish {
        RoomsWish {
            shows: all(names),
            ..RoomsWish::default()
        }
    }

    fn without(names: &[&str]) -> RoomsWish {
        RoomsWish {
            without: all(names),
            ..RoomsWish::default()
        }
    }

    fn also(names: &[&str]) -> RoomsWish {
        RoomsWish {
            also: all(names),
            ..RoomsWish::default()
        }
    }

    fn larger(larger: i8) -> RoomsWish {
        RoomsWish {
            larger,
            ..RoomsWish::default()
        }
    }

    fn keeps(keeps: Keeps) -> RoomsWish {
        RoomsWish {
            keeps: Some(keeps),
            ..RoomsWish::default()
        }
    }

    #[test]
    fn plain_sentences_need_no_model() {
        let over = RoomsWish {
            starts_over: true,
            ..RoomsWish::default()
        };
        let hall = || Keeps::Now(Some("Hall".into()));
        for (wanted, sentences) in [
            (
                RoomsWish {
                    larger: 1,
                    ..only(&["lamps"])
                },
                &[
                    "Only the lamps, and larger",
                    "only the lamps and larger.",
                    "Show me only the lamps, larger please",
                ][..],
            ),
            (
                only(&["Lampen", "Türen"]),
                &[
                    "Nur die Lampen und Türen",
                    "Bitte nur Lampen, Türen",
                    "zeig mir nur die Lampen und die Türen",
                ],
            ),
            (
                only(&["lamps", "kitchen"]),
                &["only the lamps in the kitchen", "just my lamps in kitchen"],
            ),
            (
                shows(&["kitchen"]),
                &["kitchen", "show me the kitchen", "open the kitchen please"],
            ),
            (shows(&["Flur"]), &["zeige den Flur", "Flur", "öffne Flur"]),
            (
                without(&["doors"]),
                &["without the doors", "hide doors", "the doors away"],
            ),
            (
                without(&["Türen"]),
                &["ohne die Türen", "blende die Türen aus", "Türen weg"],
            ),
            (
                also(&["doors"]),
                &["also the doors", "add the doors", "the doors too"],
            ),
            (
                also(&["Fenster"]),
                &["auch die Fenster", "die Fenster auch", "Fenster dazu"],
            ),
            (
                larger(1),
                &[
                    "larger",
                    "make it a bit larger",
                    "Mach es größer",
                    "noch größer bitte",
                    "mach alles etwas größer",
                ],
            ),
            (larger(-1), &["smaller", "mach das kleiner"]),
            (larger(2), &["larger, larger", "larger larger"]),
            (
                over.clone(),
                &["everything", "show everything again please", "Zeig alles"][..],
            ),
            (
                RoomsWish {
                    without: all(&["lamps"]),
                    ..over
                },
                &["everything except the lamps", "show all without the lamps"],
            ),
            (
                keeps(Keeps::Now(None)),
                &[
                    "keep it",
                    "save this view",
                    "Speichere das",
                    "behalte das so",
                ],
            ),
            (
                keeps(hall()),
                &[
                    "save this as Hall",
                    "Keep this view as Hall",
                    "speichere die Ansicht als Hall",
                ],
            ),
            (
                keeps(Keeps::Name("Hall".into())),
                &["call it Hall", "Nenne sie Hall", "rename this view to Hall"],
            ),
            (
                keeps(Keeps::NoLonger),
                &["remove this view", "forget it", "Lösche die Ansicht"],
            ),
            (
                RoomsWish {
                    keeps: Some(Keeps::NoLonger),
                    ..shows(&["Hall"])
                },
                &["remove the view Hall", "entferne Hall"],
            ),
            (
                RoomsWish {
                    larger: 1,
                    keeps: Some(hall()),
                    ..only(&["lamps"])
                },
                &["only the lamps, larger, and save it as Hall"],
            ),
            (
                kiosk(),
                &[
                    "kiosk mode",
                    "Kiosk-Modus bitte",
                    "start kiosk mode",
                    "show this view in kiosk mode",
                    "Zeig das im Kioskmodus",
                    "use it as a kiosk",
                ],
            ),
            (
                RoomsWish {
                    where_shown: true,
                    ..shows(&["Hall"])
                },
                &[
                    "show Hall in kiosk mode",
                    "Hall, kiosk mode",
                    "Hall as a kiosk",
                ],
            ),
            (
                RoomsWish {
                    where_shown: true,
                    ..keeps(hall())
                },
                &["save it as Hall, in kiosk mode"],
            ),
        ] {
            for sentence in sentences {
                assert_eq!(wanted_rooms(sentence), Some(wanted.clone()), "{sentence}");
            }
        }
    }

    fn kiosk() -> RoomsWish {
        RoomsWish {
            where_shown: true,
            ..RoomsWish::default()
        }
    }

    /// The model gets what is not understood as a whole.
    #[test]
    fn whatever_is_unclear_is_for_a_model() {
        for sentence in [
            "",
            "  ",
            "please",
            "Is the kitchen warm?",
            "without the lamps in the kitchen",
            "call Hall",
            "save the lamps",
            "save it as",
            "remove Hall, kiosk mode",
            "how does the kiosk mode of the neighbours work and what do they pay for it",
            "Only the lamps. And a story",
            "only the things that somebody has used during the last week",
            &"only lamps ".repeat(30),
        ] {
            assert_eq!(wanted_rooms(sentence), None, "{sentence}");
        }
    }

    #[test]
    fn kinds_have_a_name_in_both_languages() {
        assert_eq!(room_kind("Lampen"), Some(RoomPart::Lamps));
        assert_eq!(room_kind("lights"), Some(RoomPart::Lamps));
        assert_eq!(room_kind("Türen"), Some(RoomPart::Doors));
        assert_eq!(room_kind("other things"), Some(RoomPart::Others));
        assert_eq!(room_kind("lamps windows"), None);
        assert_eq!(room_kind(""), None);
        let names = || KINDS.iter().flat_map(|(names, _)| names.split('|'));
        for name in names() {
            assert_eq!(names().filter(|other| *other == name).count(), 1, "{name}");
        }
    }

    fn call(arguments: &str) -> String {
        format!(r#"{{"name": "{CHANGE_ROOMS}", "arguments": {arguments}}}"#)
    }

    #[test]
    fn a_model_can_change_the_view_of_the_rooms() {
        for (arguments, wanted) in [
            (
                r#"{"only": "the lamps, Doors", "size": "larger"}"#,
                RoomsWish {
                    larger: 1,
                    ..only(&["lamps", "Doors"])
                },
            ),
            (
                r#"{"only": ["lamps", "Kitchen"]}"#,
                only(&["lamps", "Kitchen"]),
            ),
            (
                r#"{"only": "everything", "without": "Pump", "size": null, "open": ""}"#,
                RoomsWish {
                    starts_over: true,
                    ..without(&["Pump"])
                },
            ),
            (r#"{"open": "Hall"}"#, shows(&["Hall"])),
            (r#"{"remove": "yes"}"#, keeps(Keeps::NoLonger)),
            (r#"{"kiosk": "yes"}"#, kiosk()),
            (
                r#"{"keep_as": "Hall"}"#,
                keeps(Keeps::Now(Some("Hall".into()))),
            ),
        ] {
            let answer = call(arguments);
            assert_eq!(read(&answer), Answer::Call(Call::ChangeRooms));
            assert_eq!(rooms_wish(&answer), Some(wanted), "{arguments}");
        }
        for arguments in ["{}", r#"{"only": 5}"#, r#"{"size": "huge"}"#] {
            assert_eq!(rooms_wish(&call(arguments)), None, "{arguments}");
        }
        assert_eq!(read(&call(r#"{"color": "red"}"#)), Answer::Unusable);
        assert_eq!(Call::ChangeRooms.consent(), Consent::Never);
    }

    #[test]
    fn a_model_learns_of_it_only_at_the_page() {
        assert!(ACTIONS.iter().all(|other| other.name != CHANGE_ROOMS));
        let text = about_rooms();
        assert!(text.contains(CHANGE_ROOMS));
        assert!(text.len() < 1500, "{} bytes", text.len());
    }
}
