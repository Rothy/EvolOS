//! Finds out whether the user wants the open view to be different.

use alloc::string::String;

use super::{
    ARTICLES, BEFORE_MAKE, BETWEEN, BOUNDARIES, ELSEWHERE, GERMAN_BEFORE_MAKE, NEEDS, after_one_of,
    has, is_question, is_short, polite, without,
};
use crate::parts;

/// What a view consists of. A longer word may end with one of them.
const PARTS: &str = "button buttons field fields checkbox checkboxes slider sliders color colors \
    colour colours font fonts heading headings headline headlines column columns border borders \
    background backgrounds icon icons knopf knöpfe knöpfen schaltfläche schaltflächen feld felder \
    farbe farben schrift schriftart schriftgröße überschrift überschriften spalte spalten rahmen \
    hintergrund symbol symbole regler";

/// They hold what the user collects, so many words about them are no wish.
const HOLDERS: &str = "list lists table tables chart charts diagram diagrams liste listen tabelle \
    tabellen diagramm diagramme";

const LOOKS: &str = "bigger larger smaller darker brighter lighter wider narrower bold bolder \
    prettier nicer rounder red green blue yellow orange pink purple violet black white gray grey \
    brown turquoise colorful größer kleiner dunkler heller breiter schmaler fett schöner hübscher \
    runder rot grün blau gelb rosa lila violett schwarz weiß grau braun türkis bunt bunter";

const TO_LOOK: &str = "make change color colour paint mach mache ändere änder färbe machen ändern \
    färben";

const TO_ARRANGE: &str = "add move hide enlarge shrink füge verschiebe verstecke vergrößere \
    verkleinere hinzufügen einfügen verschieben verstecken vergrößern verkleinern";

const TO_REPLACE: &str = "remove rename replace swap entferne benenne ersetze tausche entfernen \
    umbenennen ersetzen tauschen austauschen";

/// Behind the things in German.
const ENDS: &str = "hinzu ein aus um weg";

const SHOULD: &str = "should soll sollen sollte sollten";

/// All of the view.
const EVERYTHING: &str = "it everything all view text texts letters es alles ansicht texte \
    buchstaben";

/// Something else on this computer or in the room has these too.
const NOT_IN_VIEWS: &str = "keyboard tastatur mouse maus network netzwerk zone zeitzone driver \
    treiber model modell computer pc laptop rechner screen bildschirm monitor light lights lamp \
    licht lichter lampe";

/// Whether the user clearly wants the open view to look or work in another
/// way, in English or German. In doubt it says no: what a person writes at a
/// view is mostly about what it holds.
pub fn is_wish_for_change(text: &str) -> bool {
    let text = text.trim();
    if !is_short(text) {
        return false;
    }
    let mut is_wish = false;
    for sentence in parts(text, |letter| matches!(letter, '?' | '!')) {
        let sentence = polite(&sentence);
        let is_other = |word: &String| has(ELSEWHERE, word) || has(NOT_IN_VIEWS, word);
        if is_question(sentence) || sentence.iter().any(is_other) {
            return false;
        }
        is_wish |= wants_a_change(sentence);
    }
    is_wish
}

fn wants_a_change(words: &[String]) -> bool {
    if let Some(place) = words.iter().position(|word| has(SHOULD, word)) {
        let (what, how) = words.split_at(place);
        let is_here = what
            .iter()
            .any(|word| is_part(word) || has(EVERYTHING, word));
        return is_here && how.iter().any(|word| has(LOOKS, word));
    }
    // German puts the verb at the end.
    if let Some(rest) = after_one_of(words, GERMAN_BEFORE_MAKE)
        && let Some((verb, things)) = rest.split_last()
        && is_order(verb, things)
    {
        return true;
    }
    let order = after_one_of(words, BEFORE_MAKE).unwrap_or(words);
    let order = without(order, |word| has(BETWEEN, word));
    if let Some((verb, things)) = order.split_first()
        && is_order(verb, things)
    {
        return true;
    }
    // "I need another button"
    let needs = after_one_of(words, NEEDS);
    needs.is_some_and(|things| object(things).last().is_some_and(|last| is_part(last)))
}

fn is_order(verb: &str, things: &[String]) -> bool {
    let things = object_with_rest(things);
    let object = object(things);
    let is_new = object.first().is_some_and(|first| has(ARTICLES, first));
    let has_part = object.iter().any(|word| is_part(word));
    if has(TO_LOOK, verb) {
        // "Make a blue one" is about something new.
        return !is_new && (has_part || things.iter().any(|word| has(LOOKS, word)));
    }
    if has(TO_ARRANGE, verb) {
        return has_part || object.last().is_some_and(|last| has(HOLDERS, last));
    }
    has(TO_REPLACE, verb) && has_part
}

fn object_with_rest(things: &[String]) -> &[String] {
    without(things, |word| has(BETWEEN, word))
}

/// "Add milk to the list" is about milk.
fn object(things: &[String]) -> &[String] {
    let things = object_with_rest(things);
    let is_end = |word: &String| has(BOUNDARIES, word) && !has("der die das den dem", word);
    let mut end = things.iter().position(is_end).unwrap_or(things.len());
    while end > 0 && has(ENDS, &things[end - 1]) {
        end -= 1;
    }
    &things[..end]
}

fn is_part(word: &str) -> bool {
    let mut all = PARTS.split_whitespace();
    all.any(|part| word == part || part.chars().count() > 4 && word.ends_with(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_wants_something_different_gets_it() {
        for wish in [
            "Make the buttons bigger",
            "make it blue",
            "Please make everything a bit larger!",
            "Can you make the text darker?",
            "Change the color",
            "change the background to green",
            "Add a button that empties the list",
            "Add another column for the price",
            "add a red button",
            "Add a chart",
            "Now add a list of my friends",
            "Could you add a field for the date?",
            "Remove the second button",
            "Rename the button to Go",
            "Replace the heading with my name",
            "Hide the table",
            "Move the list to the top",
            "The buttons should be bigger",
            "Everything should be a little smaller.",
            "I need another button",
            "I would like to have a different color",
            "I want bigger buttons",
            "Great! Now make the letters bold",
            "Mach die Knöpfe größer",
            "Mach es blau",
            "mach bitte alles etwas kleiner",
            "Ändere die Farbe",
            "Füge noch einen Knopf hinzu",
            "Füge eine Spalte Preis hinzu",
            "Füge eine Tabelle ein",
            "Entferne den Zurückknopf",
            "Kannst du die Knöpfe größer machen?",
            "Kannst du bitte einen Knopf hinzufügen?",
            "Ich möchte die Hintergrundfarbe ändern",
            "Ich hätte gerne noch ein Feld",
            "Die Knöpfe sollen größer sein",
            "Die Schrift sollte dunkler sein",
        ] {
            assert!(is_wish_for_change(wish), "{wish}");
        }
    }

    #[test]
    fn everything_else_is_about_what_the_view_holds() {
        for text in [
            "",
            "Add",
            "Add milk",
            "Add milk to the list",
            "Add a blue car to the list",
            "Add the list price",
            "Remove the milk",
            "Remove everything from the list",
            "Change milk to butter",
            "Press the green button",
            "Click the button",
            "Fill in the fields",
            "How much is it?",
            "What does the blue button do?",
            "Why is the text red?",
            "Is the button broken?",
            "Should the buttons be bigger?",
            "The button is broken",
            "I like the color",
            "Don't make it bigger",
            "Make it shorter",
            "Make the text shorter",
            "Make a joke",
            "Make a list of the planets",
            "Make a flibber with two buttons",
            "Build a blue flibber",
            "I need a flibber",
            "I need a list",
            "My house should be blue",
            "Make the light blue",
            "Make the screen brighter",
            "Change the keyboard layout",
            "Show my hardware",
            "Füge Milch hinzu",
            "Füge Milch zur Liste hinzu",
            "Entferne die Milch",
            "Mach das kürzer",
            "Mach das Licht heller",
            "Mach eine Liste von Planeten",
            "Wie ändere ich die Farbe?",
            "Was macht der Knopf?",
            "Drücke den Knopf",
            "Kannst du die Milch hinzufügen?",
            "Kannst du das machen?",
            "Ich möchte ein Haus kaufen",
            "Mein Auto soll blau sein",
            // Somebody pasted these.
            "Make it blue\nand green",
        ] {
            assert!(!is_wish_for_change(text), "{text}");
        }
        let long = "Make it blue. Make it green. ".repeat(10);
        assert!(!is_wish_for_change(&long));
        for text in [
            &"füge ein ein ".repeat(10_000),
            "\u{0}",
            "...",
            "make",
            "ein",
        ] {
            is_wish_for_change(text);
        }
    }
}
