//! Fills a sentence of an automation. The same sentence is what a person reads, what a
//! model reads, and the editor in which each part can be tapped.

use alloc::{string::String, vec::Vec};
use evolos_protocol::PlanDoes;

use super::words::{self, Begins};

/// What can be different in an automation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// What starts it. Also the way from a time to a contact.
    Start,
    Time,
    Days,
    /// Whether the contact goes on or off.
    On,
    /// The value, and its side.
    Limit,
    Target,
    /// What EvolOS tells the person.
    Words,
    Does,
    For,
    /// Only at some time of day.
    Between,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Piece {
    pub text: String,
    pub part: Option<Part>,
    /// A person still has to choose it.
    pub is_open: bool,
}

/// What stands in a sentence.
#[derive(Clone, Debug)]
pub(super) struct Said {
    pub begins: Begins,
    /// The contact or the value. `None` if there is no start yet, and for a time.
    pub start: Option<String>,
    pub minute: u16,
    pub days: u8,
    /// Of a single time, in words.
    pub day: String,
    /// The same for sunrise and sunset.
    pub sun: String,
    pub value: String,
    pub target: Option<String>,
    /// The own words of the person, or nothing.
    pub words: String,
    pub does: PlanDoes,
    pub between: Option<(u16, u16)>,
}

impl Said {
    /// The text of a slot, and what it belongs to.
    fn slot(&self, name: &str) -> (Option<Part>, String, bool) {
        let time = |of: fn((u16, u16)) -> u16| self.between.map(of).map(words::time);
        let (part, text) = match name {
            "start" => {
                let text = self.start.clone();
                let is_open = text.is_none();
                let text = text.unwrap_or_else(|| words::CHOOSE_START.into());
                return (Some(Part::Start), text, is_open);
            }
            "target" => {
                let text = self.target.clone();
                let is_open = text.is_none();
                let text = text.unwrap_or_else(|| words::CHOOSE_TARGET.into());
                return (Some(Part::Target), text, is_open);
            }
            "words" if self.words.is_empty() => {
                return (Some(Part::Words), words::CHOOSE_WORDS.into(), true);
            }
            "words" => (Part::Words, self.words.clone()),
            "time" => (Part::Time, words::time(self.minute)),
            "days" => (Part::Days, words::days_in_sentence(self.days)),
            "day" => (Part::Days, self.day.clone()),
            "sun" => (Part::Time, self.sun.clone()),
            "value" => (Part::Limit, self.value.clone()),
            "for" => {
                let PlanDoes::OnFor(seconds) = self.does else {
                    return (None, String::new(), false);
                };
                (Part::For, words::span(seconds))
            }
            "from" => (Part::Between, time(|both| both.0).unwrap_or_default()),
            "to" => (Part::Between, time(|both| both.1).unwrap_or_default()),
            _ => return (None, String::new(), false),
        };
        (Some(part), text, false)
    }

    fn fill(&self, template: &str, pieces: &mut Vec<Piece>) {
        let mut rest = template;
        while let Some((before, after)) = rest.split_once('{') {
            let (inside, after) = after.split_once('}').unwrap_or((after, ""));
            push(pieces, before);
            let (part, text, is_open) = match inside.split_once('|') {
                Some((name, text)) => {
                    let part = match name {
                        "on" => Part::On,
                        "limit" => Part::Limit,
                        "between" => Part::Between,
                        "you" => Part::Target,
                        "words" => Part::Words,
                        _ => Part::Does,
                    };
                    (Some(part), text.into(), false)
                }
                None => self.slot(inside),
            };
            pieces.push(Piece {
                text,
                part,
                is_open,
            });
            rest = after;
        }
        push(pieces, rest);
    }

    /// With `asks`, it also says what a person could add.
    pub fn pieces(&self, asks: bool) -> Vec<Piece> {
        let mut pieces = Vec::new();
        self.fill(words::sentence(self.begins, self.does), &mut pieces);
        let can_be_limited = !matches!(
            self.begins,
            Begins::Time | Begins::Once | Begins::Sun | Begins::Nothing
        );
        // With a time, they stand in the first sentence.
        let is_at_time = matches!(self.begins, Begins::Time | Begins::Once | Begins::Sun);
        if self.does == PlanDoes::Tells && !is_at_time {
            let says = match self.words.is_empty() {
                false => words::SAYS,
                true if asks => words::SAYS_WHAT,
                true => "",
            };
            if !says.is_empty() {
                push(&mut pieces, " ");
                self.fill(says, &mut pieces);
            }
        }
        if self.between.is_some() {
            push(&mut pieces, " ");
            self.fill(words::ONLY_FROM, &mut pieces);
        } else if asks && can_be_limited {
            push(&mut pieces, " ");
            self.fill(words::ALWAYS, &mut pieces);
        }
        pieces
    }

    pub fn text(&self) -> String {
        let pieces = self.pieces(false);
        let text: String = pieces.iter().map(|piece| piece.text.as_str()).collect();
        // A name can stand at the beginning.
        let mut letters = text.chars();
        let first = letters.next().map(char::to_uppercase);
        first.into_iter().flatten().chain(letters).collect()
    }
}

fn push(pieces: &mut Vec<Piece>, text: &str) {
    if !text.is_empty() {
        pieces.push(Piece {
            text: text.into(),
            part: None,
            is_open: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const ALL: [Begins; 10] = [
        Begins::Nothing,
        Begins::Time,
        Begins::Once,
        Begins::Sun,
        Begins::GoesOn,
        Begins::GoesOff,
        Begins::Opens,
        Begins::Closes,
        Begins::Above,
        Begins::Below,
    ];
    const DOES: [PlanDoes; 6] = [
        PlanDoes::TurnsOn,
        PlanDoes::TurnsOff,
        PlanDoes::Turns,
        PlanDoes::OnFor(600),
        PlanDoes::While,
        PlanDoes::Tells,
    ];

    fn said(begins: Begins, does: PlanDoes) -> Said {
        Said {
            begins,
            start: Some("the door".into()),
            minute: 22 * 60,
            days: evolos_protocol::EVERY_DAY,
            day: "Only today".into(),
            sun: words::by_sun(true, 0),
            value: "25 °C".into(),
            target: Some("Garden lights".into()),
            words: "Garden lights!".into(),
            does,
            between: None,
        }
    }

    #[test]
    fn each_combination_is_a_whole_sentence_of_its_own() {
        let mut seen = BTreeSet::new();
        for begins in ALL {
            for does in DOES {
                let text = said(begins, does).text();
                assert!(
                    text.ends_with('.') && text.contains("Garden lights"),
                    "{text}"
                );
                assert!(!text.contains(['{', '}', '|']), "{text}");
                assert!(!text.contains("  ") && !text.contains(" ."), "{text}");
                assert_eq!(text.contains("10 minutes"), does == PlanDoes::OnFor(600));
                assert!(seen.insert(text.clone()), "{text}");
            }
        }
    }

    #[test]
    fn it_reads_like_somebody_said_it() {
        let text = |begins, does| said(begins, does).text();
        assert_eq!(
            text(Begins::Time, PlanDoes::TurnsOff),
            "Every day at 22:00, EvolOS turns Garden lights off."
        );
        let night = Said {
            between: Some((22 * 60, 6 * 60)),
            ..said(Begins::Opens, PlanDoes::OnFor(600))
        };
        assert_eq!(
            night.text(),
            "When the door opens, EvolOS turns Garden lights on for 10 minutes. EvolOS does this \
             only from 22:00 to 06:00."
        );
        assert_eq!(
            text(Begins::Above, PlanDoes::While),
            "While the door is above 25 °C, EvolOS keeps Garden lights on."
        );
    }

    #[test]
    fn a_person_reads_what_they_will_be_told() {
        let night = Said {
            between: Some((22 * 60, 6 * 60)),
            words: "Who is there?".into(),
            ..said(Begins::Opens, PlanDoes::Tells)
        };
        assert_eq!(
            night.text(),
            "When the door opens, EvolOS tells you. EvolOS says \"Who is there?\". EvolOS does \
             this only from 22:00 to 06:00."
        );
        let empty = |begins| Said {
            words: String::new(),
            ..said(begins, PlanDoes::Tells)
        };
        let door = empty(Begins::Opens);
        assert_eq!(door.text(), "When the door opens, EvolOS tells you.");
        let is_open = |said: Said| said.pieces(true).iter().any(|piece| piece.is_open);
        assert!(!is_open(door) && is_open(empty(Begins::Time)));
    }

    #[test]
    fn the_sun_is_said_like_a_time() {
        for (sets, after, sun, today) in [
            (true, 0, "at sunset", "Sunset, 16:02"),
            (false, 0, "at sunrise", "Sunrise, 16:02"),
            (
                true,
                -30,
                "30 minutes before sunset",
                "Before sunset, 16:02",
            ),
            (
                false,
                -1,
                "1 minute before sunrise",
                "Before sunrise, 16:02",
            ),
            (true, 60, "1 hour after sunset", "After sunset, 16:02"),
            (
                false,
                90,
                "90 minutes after sunrise",
                "After sunrise, 16:02",
            ),
        ] {
            let said = Said {
                sun: words::by_sun(sets, after),
                ..said(Begins::Sun, PlanDoes::TurnsOn)
            };
            let expected = format!("Every day {sun}, EvolOS turns Garden lights on.");
            assert_eq!(said.text(), expected);
            assert_eq!(words::sun_today(sets, after, Some(962)), today);
        }
        assert_eq!(words::sun_today(true, 0, None), "Sunset");
    }

    #[test]
    fn a_single_day_has_the_date_that_people_know() {
        // Friday, 1 January 2027.
        const FRIDAY: u32 = 20_819;
        for (day, short, long) in [
            (FRIDAY, "today", "Only today"),
            (FRIDAY + 1, "tomorrow", "Only tomorrow"),
            (FRIDAY - 1, "yesterday", "Only yesterday"),
            (FRIDAY + 3, "Monday, 4 January", "Only on Monday, 4 January"),
            (
                FRIDAY + 58,
                "Sunday, 28 February",
                "Only on Sunday, 28 February",
            ),
            (FRIDAY + 59, "Monday, 1 March", "Only on Monday, 1 March"),
            (
                FRIDAY + 364,
                "Friday, 31 December",
                "Only on Friday, 31 December",
            ),
            // 2028 has one day more.
            (
                FRIDAY + 365 + 59,
                "Tuesday, 29 February",
                "Only on Tuesday, 29 February",
            ),
        ] {
            assert_eq!(words::day(day, Some(FRIDAY)), short);
            assert_eq!(words::day_in_sentence(day, Some(FRIDAY)), long);
        }
        assert_eq!(words::day(0, None), "Thursday, 1 January");
        assert_eq!(
            Said {
                day: words::day_in_sentence(FRIDAY + 3, None),
                ..said(Begins::Once, PlanDoes::TurnsOff)
            }
            .text(),
            "Only on Monday, 4 January at 22:00, EvolOS turns Garden lights off."
        );
    }

    #[test]
    fn what_is_not_chosen_yet_can_be_tapped() {
        let empty = Said {
            start: None,
            target: None,
            ..said(Begins::Nothing, PlanDoes::TurnsOn)
        };
        let pieces = empty.pieces(true);
        let open = pieces.iter().filter(|piece| piece.is_open);
        let open: Vec<Option<Part>> = open.map(|piece| piece.part).collect();
        assert_eq!(open, [Some(Part::Start), Some(Part::Target)]);
        let parts = said(Begins::Below, PlanDoes::TurnsOn).pieces(true);
        let parts = parts.iter().filter_map(|piece| piece.part);
        let parts: Vec<Part> = parts.collect();
        use Part::{Between, Does, Limit, Start, Target};
        assert_eq!(parts, [Start, Limit, Limit, Target, Does, Between]);
    }

    #[test]
    fn days_are_read_at_a_glance() {
        for (days, short, long) in [
            (0b111_1111, "every day", "Every day"),
            (0b001_1111, "Monday to Friday", "From Monday to Friday"),
            (0b110_0000, "Saturday and Sunday", "On Saturday and Sunday"),
            (
                0b001_0101,
                "Mon, Wed, Fri",
                "On Monday, Wednesday and Friday",
            ),
            (0b100_0000, "Sunday", "On Sunday"),
            (0, "on no day", "Choose a day, and"),
        ] {
            assert_eq!(words::days(days), short);
            assert_eq!(words::days_in_sentence(days), long);
        }
    }
}
