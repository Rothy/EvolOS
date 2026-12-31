//! Finds out whether the user wants something to use, not an answer.

mod change;

use alloc::string::String;

use crate::{FILLERS, QUESTIONS, parts, starts_with_one_of};
pub use change::is_wish_for_change;

const GERMAN_QUESTIONS: &str = "was wer wie wo wann warum wieso weshalb welche welcher welches \
    ist sind gibt hast kennst erkläre erklär schreib schreibe übersetze beschreibe erzähl erzähle \
    sag nenne";

const GREETINGS: &str = "hi hello hallo bitte also evolos mal danke thanks";

/// After one of these comes what the user would like to have.
const NEEDS: &[&str] = &[
    "i need",
    "i want",
    "i would like",
    "i would love",
    "id like",
    "id love",
    "i could use",
    "we need",
    "we want",
    "we would like",
    "ich brauche",
    "ich brauch",
    "ich bräuchte",
    "ich benötige",
    "ich möchte",
    "ich will",
    "ich hätte gern",
    "ich hätte gerne",
    "ich wünsche mir",
    "wir brauchen",
    "wir bräuchten",
    "wir möchten",
    "wir hätten gern",
    "wir hätten gerne",
];

/// The same with an order, such as "I need you to build a".
const BEFORE_MAKE: &[&str] = &[
    "can you",
    "could you",
    "would you",
    "will you",
    "i need you to",
    "i want you to",
    "i would like you to",
    "id like you to",
    "lets",
    "help me",
    "i need to",
    "i want to",
    "i would like to",
    "id like to",
];

const MAKE: &str = "build make create design develop program generate bau baue erstell erstelle \
    mach mache entwickle entwirf programmier programmiere bastel bastle generiere";

const GERMAN_BEFORE_MAKE: &[&str] = &[
    "kannst du",
    "könntest du",
    "würdest du",
    "ich möchte",
    "ich will",
    "ich würde gern",
    "ich würde gerne",
    "wir möchten",
];

/// German puts them at the end.
const TO_MAKE: &str =
    "bauen erstellen machen programmieren entwickeln entwerfen basteln generieren";

/// Can stand before the thing.
const BETWEEN: &str = "me us please just also mir uns bitte mal doch noch gern gerne jetzt nur \
    einfach now really schnell quickly to have dafür";

const ARTICLES: &str = "a an another ein eine einen nen ne";

const SOMETHING: &str = "something etwas was";

/// "Something to" and "etwas, womit", but not "etwas Ruhe".
const AFTER_SOMETHING: &str = "to that for where with which small simple mit zum für womit das um \
    wo kleines einfaches";

/// Here ends what the thing is called.
const BOUNDARIES: &str = "for of to that with which where when in on at as by near so and but \
    about from between because before after until now today tomorrow please für um der die das dem \
    den mit zum zur bei beim über und aber wo womit damit weil aus auf von zu im bitte jetzt heute \
    morgen haben";

/// "A list of" and "a table of" are answers.
const ANSWERS_WITH_OF: &str = "list table liste tabelle set series";

/// Texts, code, people and things of the world. No view can be them. A
/// longer German word may end with one of them.
const NO_VIEWS: &[&str] = &[
    "account address advice analysis answer antwort anleitung apology argument article artikel \
     aufsatz ausrede beispiel bericht beschreibung bewerbung bio blog brief book buch caption \
     comparison definition description dialogue email entschuldigung erklärung essay example \
     excuse explanation fact gedicht geschichte guess haiku hint hinweis idea idee introduction \
     joke letter lied limerick lösung mail meinung message motto nachricht name namen opinion \
     outline overview paragraph plan poem post proof quote rat ratschlag reason recipe \
     recommendation report rezept satz sentence slogan solution song speech spruch story \
     suggestion summary synonym text tip tipp title titel translation tweet übersetzung überblick \
     vorschlag way weg witz word wort zitat zusammenfassung",
    "number reim rhyme riddle rätsel zahl zufallszahl",
    "class code dockerfile formel formula function funktion html logo image bild photo picture \
     password passwort query regex script skript video website webseite",
    "automation automatisierung",
    "computer connection driver keyboard layout model modell neustart restart treiber verbindung",
    "electrician elektriker klempner plumber",
    "apartment appointment arzt auto beer bier break cake car change chance coffee decision \
     dentist difference divorce doctor dog drink eis fire flight flug freund freundin friend gift \
     geschenk haus hand haircut hilfe holiday hotel house hug hund job kaffee kind kuchen lawyer \
     loan mistake moment nap pause pet phone pizza present termin tier urlaub vacation visa visum \
     wohnung wunder",
];

/// Whoever names one of these wants something for another place, or is hungry.
const ELSEWHERE: &str = "bash css drink eat essen excel html java javascript latex powershell \
    python read rust sql trinken typescript watch wear";

/// In letters. Whoever writes or pastes more tells something.
const LONGEST_WISH: usize = 200;

/// Whether the user clearly wants to have something to use, in English or
/// German. In doubt it says no, because the user can also ask with a button.
pub fn is_wish_for_view(question: &str) -> bool {
    let question = question.trim();
    if !is_short(question) {
        return false;
    }
    let mut is_wish = false;
    for sentence in parts(question, |letter| matches!(letter, '?' | '!')) {
        let sentence = polite(&sentence);
        if is_question(sentence) {
            return false;
        }
        is_wish |= wants_a_thing(sentence);
    }
    is_wish
}

fn is_short(text: &str) -> bool {
    text.chars().count() <= LONGEST_WISH && !text.contains(['\n', '\r'])
}

/// The sentence without what is only polite.
fn polite(sentence: &[String]) -> &[String] {
    without(sentence, |word| {
        FILLERS.contains(&word) || has(GREETINGS, word)
    })
}

fn is_question(sentence: &[String]) -> bool {
    let first = sentence.first().map_or("", String::as_str);
    starts_with_one_of(sentence, QUESTIONS) || has(GERMAN_QUESTIONS, first)
}

fn has(all: &str, word: &str) -> bool {
    all.split_whitespace().any(|one| one == word)
}

/// Leaves words out at the start.
fn without(words: &[String], is_out: impl Fn(&str) -> bool) -> &[String] {
    let start = words.iter().take_while(|word| is_out(word)).count();
    &words[start..]
}

fn wants_a_thing(words: &[String]) -> bool {
    if words.iter().any(|word| has(ELSEWHERE, word)) {
        return false;
    }
    if words.iter().any(|word| has(TO_MAKE, word))
        && let Some(rest) = after_one_of(words, GERMAN_BEFORE_MAKE)
    {
        return is_thing(rest);
    }
    let order = after_one_of(words, BEFORE_MAKE).unwrap_or(words);
    let order = without(order, |word| has(BETWEEN, word));
    if let Some((_, rest)) = order.split_first().filter(|(verb, _)| has(MAKE, verb)) {
        return is_thing(rest);
    }
    let Some(rest) = after_one_of(words, NEEDS) else {
        return false;
    };
    // "Ich möchte ein Haus kaufen" is a plan for the life outside.
    let can_be_plan = words[1].starts_with("möcht") || words[1] == "will";
    let last = words.last().map_or("", String::as_str);
    let is_plan = can_be_plan && last != "haben" && (last.ends_with("en") || last.ends_with("rn"));
    !is_plan && is_thing(rest)
}

/// What follows the longest of these starts.
fn after_one_of<'a>(words: &'a [String], starts: &[&str]) -> Option<&'a [String]> {
    let fitting = starts
        .iter()
        .filter(|start| starts_with_one_of(words, &[start]));
    let longest = fitting.map(|start| start.split(' ').count()).max()?;
    Some(&words[longest..])
}

fn is_thing(words: &[String]) -> bool {
    let words = without(words, |word| has(BETWEEN, word));
    let Some((first, rest)) = words.split_first() else {
        return false;
    };
    if has(SOMETHING, first) {
        return rest.first().is_some_and(|word| has(AFTER_SOMETHING, word));
    }
    let end = rest
        .iter()
        .position(|word| has(BOUNDARIES, word) || has(TO_MAKE, word));
    let (name, after) = rest.split_at(end.unwrap_or(rest.len()));
    let Some(last) = name.last().filter(|_| has(ARTICLES, first)) else {
        return false;
    };
    let is_with_of = after.first().is_some_and(|word| has("of von", word));
    !(is_with_of && has(ANSWERS_WITH_OF, last)) && !is_no_view(last)
}

fn is_no_view(word: &str) -> bool {
    let mut all = NO_VIEWS.iter().flat_map(|all| all.split_whitespace());
    all.any(|no| word == no || no.len() > 4 && word.ends_with(no))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_wants_something_to_use_gets_a_view() {
        for wish in [
            "I need a flibber",
            "i need a small flibber for my papers",
            "I need a flibber. Please make it green.",
            "Hi! I need an easy flibber that shows my things",
            "I need a new flibber",
            "I need a word flibber",
            "Please build me a flibber",
            "build a flibber with two buttons",
            "Make a flibber",
            "make me a simple flibber please",
            "Create an app for my collection",
            "Can you build me a flibber?",
            "Could you please make a flibber for the office?",
            "Would you create a tool that compares two numbers?",
            "I want a tool to sort my things",
            "I'd like a flibber",
            "I would like to have a flibber with colors",
            "I want you to build a flibber",
            "I need you to make me a flibber",
            "Let's build a flibber",
            "I want to build a flibber",
            "Help me make a flibber",
            "I need something to keep my things in order",
            "Build me something for my collection",
            "I could use a flibber",
            "We need a flibber for the club",
            "Now make another flibber",
            "I need a flibber with a list of names",
            "Ich brauche einen Flibber",
            "ich brauche einen kleinen Flibber für meine Sachen",
            "Ich bräuchte eine App, die zwei Zahlen vergleicht",
            "Bitte baue mir einen Flibber",
            "Bau mir mal einen Flibber",
            "Erstelle eine Ansicht für meine Sammlung",
            "Mach mir bitte ein Werkzeug zum Sortieren",
            "Kannst du mir einen Flibber bauen?",
            "Könntest du bitte eine kleine App erstellen, die meine Sachen zeigt?",
            "Ich möchte einen Flibber",
            "Ich möchte einen Flibber haben",
            "Ich möchte mir einen Flibber bauen",
            "Ich hätte gerne einen Flibber mit zwei Knöpfen",
            "Hallo, ich brauche einen Flibber!",
            "Ich brauche etwas, womit ich meine Sachen sortieren kann",
            "Ich brauche etwas zum Vergleichen von zwei Zahlen",
            "Programmiere mir einen Flibber",
            "Wir brauchen einen Flibber für den Verein",
        ] {
            assert!(is_wish_for_view(wish), "{wish}");
        }
    }

    #[test]
    fn everything_else_is_answered() {
        for question in [
            "",
            "?!",
            "a",
            "I need",
            "I need a",
            "Build",
            "Make me",
            "Hello",
            "What is a flibber?",
            "How do I build a flibber?",
            "How can I make a cake?",
            "Why do I need a flibber?",
            "Do I need a flibber?",
            "Explain what a flibber is",
            "Write a poem about the sea",
            "Write me a story",
            "Make a joke",
            "Create a poem about the sea",
            "Create a short summary of this text",
            "Make a list of the planets",
            "Make me a table of the largest cities",
            "Make it shorter",
            "Make the text shorter",
            "Make sure that it is right",
            "Create a Python script that renames files",
            "Build a flibber in Python",
            "Create a function that adds two numbers",
            "I need help",
            "I need help with my homework",
            "I need a break",
            "I need a quick answer",
            "I need a doctor",
            "I need a recipe for pancakes",
            "I need a good idea for a present",
            "I need a name for my dog",
            "I need to know how tall the tower is",
            "I need to buy a car",
            "I want to learn English",
            "I want a pizza",
            "I need something to eat",
            "I need some advice",
            "I do not need a flibber",
            "I don't need a flibber",
            "I had to build a flibber yesterday",
            "My friend needs a flibber",
            "I need a flibber. What does one cost?",
            "I bought a flibber. Is it any good?",
            "Translate: I need a flibber",
            "I need a different keyboard layout",
            "I need a fixed address in the network",
            "I need a restart",
            "Restart the computer",
            "Show my hardware",
            "Find models in the network",
            "Can you make a decision for me?",
            "Can you help me?",
            "Can you tell me a joke?",
            "Was ist ein Flibber?",
            "Wie baue ich einen Flibber?",
            "Wie baue ich ein Haus?",
            "Schreibe mir ein Gedicht",
            "Schreib mir eine App in Python",
            "Erstelle ein Gedicht über das Meer",
            "Erstelle ein Liebesgedicht",
            "Mach mir einen Vorschlag",
            "Mach das kürzer",
            "Mach eine Liste von Planeten",
            "Ich brauche Hilfe",
            "Ich brauche einen Arzt",
            "Ich brauche eine kurze Erklärung",
            "Ich brauche ein Kuchenrezept",
            "Ich brauche etwas Ruhe",
            "Ich brauche etwas zum Essen",
            "Ich möchte ein Haus kaufen",
            "Ich möchte einen Hund",
            "Ich möchte eine Reise nach Rom buchen",
            "Ich will wissen, wie das geht",
            "Ich brauche keinen Flibber",
            "Kannst du mir einen Witz erzählen?",
            "Kannst du mir ein Beispiel machen?",
            "Übersetze: Ich brauche einen Flibber",
            "Stell die Tastatur auf Deutsch",
            "Create a riddle about the sea",
            "I need a rhyme for orange",
            "Generate a random number",
            "I need a plumber",
            "Erstelle ein Rätsel",
            "Ich brauche einen Reim auf Haus",
            "Generiere eine Zufallszahl",
            "Ich brauche einen Elektriker",
            // Somebody pasted these.
            "I need a flibber\nIt is green",
            "Hello Kim,\n\nI need a flibber.\n\nBye",
        ] {
            assert!(!is_wish_for_view(question), "{question}");
        }
        assert!(is_wish_for_view("I need a flibber\n"));
        let long = "I need a flibber. It is green. ".repeat(10);
        assert!(!is_wish_for_view(&long));
    }

    #[test]
    fn it_survives_any_text() {
        let long = "ich brauche einen ".repeat(10_000);
        for text in [long.as_str(), "\u{0}", "...", "I need a \u{202e}", "ß İ ﬁ"] {
            is_wish_for_view(text);
        }
    }
}
