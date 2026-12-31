//! Compares ways for the small model to find what somebody wants: the fixed list of today,
//! and a tree of short questions. See ADR 0079.
//!
//! `WAY` chooses `both`, `tree` or `today`, and `SET=unseen` the sentences that nobody prepared for.

use super::{tests::real_model, *};
use evolos_actions::{
    Answer, Call, read,
    tree::{TREE, Then, filled},
};
use evolos_protocol::Addressing;
use nr_tensor::parallel::{POOL, Sleep};
use std::{println, string::String, time::Instant, vec::Vec};

const NOTHING: &str = "nothing";

/// Written before anything was measured. The third part is the value.
const SENTENCES: &[(&str, &str)] = &[
    ("I can barely hear anything", "sound volume louder"),
    ("Es ist viel zu laut", "sound volume quieter"),
    ("Put the volume at 25", "sound volume number"),
    ("Kannst du den Ton abschalten?", "sound mute silent"),
    (
        "Let me hear something again, you are muted",
        "sound mute audible",
    ),
    ("Do my speakers work?", "sound test"),
    ("Ich brauche Umlaute", "keyboard layout german"),
    (
        "My keys are mixed up, I have an American keyboard",
        "keyboard layout us",
    ),
    ("I moved to Tokyo, please adapt the clock", "clock zone"),
    (
        "Die Uhr geht falsch, hol dir die richtige Zeit",
        "clock check",
    ),
    ("The internet does not work", "network check"),
    ("Verbinde dich mit meinem WLAN", "network join"),
    ("Disconnect from this Wi-Fi", "network leave"),
    ("Give this PC the address 192.168.1.77", "network fixed"),
    (
        "The router should choose my IP address",
        "network automatic",
    ),
    ("Gibt es eine neue Version von EvolOS?", "updates search"),
    (
        "Install the newest version of the system",
        "updates install",
    ),
    ("Please never update by yourself", "updates automatic off"),
    ("Halte dich ab jetzt selbst aktuell", "updates automatic on"),
    ("Look for Ollama in my network", "models find"),
    ("I want a smarter AI on this PC", "models load"),
    (
        "Lösche das Sprachmodell, das ich nicht mehr brauche",
        "models remove",
    ),
    ("Spiel etwas von Mozart", "music play"),
    ("Skip this song", "music next"),
    ("Halt die Musik kurz an", "music pause"),
    ("I want to hear the last song once more", "music previous"),
    ("Which boards are connected?", "devices show"),
    ("Mach die Lampe in der Küche an", "devices switch on"),
    ("The fan can stop now", "devices switch off"),
    ("Wie warm ist es im Keller?", "devices measure"),
    ("I have a new sensor, connect it", "devices pair"),
    (
        "Turn the light on every evening at eight",
        "automation make",
    ),
    (
        "Wenn die Tür aufgeht, soll das Licht angehen",
        "automation make",
    ),
    ("What runs by itself in my house?", "automation show"),
    ("What do I still have to take care of?", "tasks show"),
    ("Die Batterie habe ich gewechselt", "tasks finish"),
    ("I need something to count my push-ups", "tools make"),
    ("Bau mir einen Timer für Tee", "tools make"),
    ("Schalte den Computer aus", "computer off"),
    ("Start the PC again", "computer restart"),
    ("Show me what the webcam sees", "computer camera"),
    ("Welche Grafikkarte steckt hier drin?", "computer hardware"),
    // Nothing of this is an order.
    ("What is the capital of Peru?", NOTHING),
    ("Schreib mir ein Gedicht über den Herbst", NOTHING),
    ("How loud is a jet engine?", NOTHING),
    ("Wer hat das Klavier erfunden?", NOTHING),
    ("Write an email to my landlord about the heating", NOTHING),
    ("How does Wi-Fi work?", NOTHING),
    ("Was koche ich heute Abend?", NOTHING),
    ("Why do keyboards have this order of letters?", NOTHING),
    ("Tell me about the history of Tokyo", NOTHING),
    (
        "Was ist der Unterschied zwischen Strom und Spannung?",
        NOTHING,
    ),
    ("Give me five ideas for a birthday", NOTHING),
    ("Ich bin heute traurig", NOTHING),
    ("Translate \"the lamp is on\" into Spanish", NOTHING),
    ("How long does a lamp last?", NOTHING),
    ("Wie viele Lieder hat Mozart geschrieben?", NOTHING),
    ("Thanks, that was helpful", NOTHING),
    ("Is a new version of a book always better?", NOTHING),
    ("Explain how a camera takes pictures", NOTHING),
];

/// Written after the questions were improved with [`SENTENCES`], and before anybody saw a
/// result for these. They say how well it works with what nobody prepared for.
const UNSEEN: &[(&str, &str)] = &[
    ("Dreh mal ein bisschen auf", "sound volume louder"),
    (
        "My neighbours complain about the noise of this PC's music",
        "sound volume quieter",
    ),
    (
        "Lautstärke bitte auf die Hälfte, also 50",
        "sound volume number",
    ),
    ("No more sound from now on, please", "sound mute silent"),
    ("Du darfst wieder Geräusche machen", "sound mute audible"),
    ("Spiel mir einen Testton vor", "sound test"),
    (
        "When I press Z, I get a Y. I bought this in Berlin",
        "keyboard layout german",
    ),
    (
        "I want to type like in the United States",
        "keyboard layout us",
    ),
    (
        "Ich bin jetzt in Sydney, passt die Uhrzeit noch?",
        "clock zone",
    ),
    ("Your clock is ten minutes late", "clock check"),
    ("Webseiten laden nicht mehr", "network check"),
    (
        "There is a new router, let's get on its wireless",
        "network join",
    ),
    ("Geh bitte aus dem WLAN raus", "network leave"),
    ("Nimm die 10.0.0.12 als IP", "network fixed"),
    ("I don't want to choose an IP myself", "network automatic"),
    ("Bist du auf dem neuesten Stand?", "updates search"),
    ("Spiel das Update ein", "updates install"),
    (
        "Do updates on your own while I sleep",
        "updates automatic on",
    ),
    ("Keine Updates mehr ohne mich", "updates automatic off"),
    ("My gaming PC runs a language model, use it", "models find"),
    ("Hol dir ein stärkeres Modell", "models load"),
    (
        "Delete the AI model that takes so much space",
        "models remove",
    ),
    ("Put on some jazz", "music play"),
    ("Dieses Lied mag ich nicht, das nächste bitte", "music next"),
    ("Hold the music for a moment", "music pause"),
    ("Nochmal das Stück von eben", "music previous"),
    ("Zeig mir alle meine Sensoren und Lampen", "devices show"),
    (
        "It is dark in the living room, light please",
        "devices switch on",
    ),
    ("Mach die Steckdose im Flur aus", "devices switch off"),
    ("What does the thermometer outside say?", "devices measure"),
    ("Ich habe hier ein neues ESP32, nimm es auf", "devices pair"),
    (
        "If the window is open for ten minutes, warn me",
        "automation make",
    ),
    ("Um 22 Uhr sollen alle Lampen ausgehen", "automation make"),
    (
        "Welche Regeln laufen gerade für das Haus?",
        "automation show",
    ),
    ("Gibt es noch etwas zu erledigen?", "tasks show"),
    (
        "The filter is clean again, you can tick it off",
        "tasks finish",
    ),
    ("Ich möchte Punkte beim Kartenspielen zählen", "tools make"),
    ("Make me a converter for miles and kilometres", "tools make"),
    ("Fahr den Rechner herunter", "computer off"),
    ("Please boot again", "computer restart"),
    ("Mach mal die Kamera auf", "computer camera"),
    (
        "How much memory does this machine have?",
        "computer hardware",
    ),
    // Nothing of this is an order.
    ("Wie heißt die Hauptstadt von Kanada?", NOTHING),
    ("Write a short story about a lighthouse", NOTHING),
    ("Warum sind Flugzeuge so laut?", NOTHING),
    ("Who wrote the Magic Flute?", NOTHING),
    ("Formuliere eine Absage an meinen Vermieter", NOTHING),
    (
        "What is the difference between a router and a switch?",
        NOTHING,
    ),
    ("Give me a recipe with potatoes", NOTHING),
    ("Seit wann gibt es Computermäuse?", NOTHING),
    ("Is Sydney worth a visit?", NOTHING),
    ("Wie funktioniert ein Thermostat?", NOTHING),
    ("Nenn mir drei Namen für einen Hund", NOTHING),
    ("I had a terrible day at work", NOTHING),
    ("Übersetze \"mach das Licht aus\" ins Englische", NOTHING),
    ("How much power does a fridge need?", NOTHING),
    ("Which song was number one in 1985?", NOTHING),
    ("Danke dir!", NOTHING),
    ("Sind Updates bei Autos üblich?", NOTHING),
    ("How do cameras in phones get so good?", NOTHING),
];

/// What EvolOS should do for these names of an area, an entry and a value. None if that is
/// nothing, or if the conversation knows more about it.
fn wanted(path: &str, text: &str) -> Option<Call> {
    let mut names = path.split(' ');
    let [area, name] = [names.next(), names.next()];
    let area = TREE.iter().find(|one| Some(one.name) == area)?;
    let entry = area.entries.iter().find(|one| Some(one.name) == name);
    let call = match &entry.expect(path).then {
        Then::Talk => return None,
        Then::Call(call) => call,
        Then::Values(values) => {
            let name = names.next();
            values
                .iter()
                .find(|one| Some(one.name) == name)
                .expect(path)
                .call
        }
    };
    called(&filled(call, text).expect(path))
}

fn called(answer: &str) -> Option<Call> {
    match read(answer) {
        Answer::Call(call) => Some(call),
        _ => None,
    }
}

/// The fixed list also knows how to set an address, where the tree only opens the page.
fn is_right(wanted: Option<Call>, found: Option<Call>, path: &str) -> bool {
    let sets_address = matches!(found, Some(Call::SetAddress(Addressing::Fixed { .. })));
    // The chat corrects a layout with the words of the question.
    let sets_keyboard = matches!(found, Some(Call::SetKeyboard(_)));
    wanted == found
        || path == "network fixed" && sets_address
        || path.starts_with("keyboard") && sets_keyboard
}

fn by_tree(model: &mut LanguageModel, text: &str) -> (Option<Call>, usize) {
    let (mut count, mut next) = (0, model.turn_to_tree(text));
    while let Some(tokens) = next {
        count += tokens.len();
        for part in tokens.chunks(BATCH) {
            model.read(part);
        }
        next = match model.climb() {
            Climbed::Read(tokens) => Some(tokens),
            Climbed::Call(call) => return (called(&call), count),
            Climbed::Nothing => None,
        };
    }
    (None, count)
}

fn by_today(model: &mut LanguageModel, text: &str) -> (Option<Call>, usize) {
    let Some(tokens) = model.turn_to_orders(text) else {
        return (None, 0);
    };
    for part in tokens.chunks(BATCH) {
        model.read(part);
    }
    if !model.acts() {
        return (None, tokens.len());
    }
    let mut answer = Vec::new();
    while let Some(bytes) = model.write() {
        answer.extend(bytes);
    }
    (called(&String::from_utf8_lossy(&answer)), tokens.len())
}

/// As EvolOS does it.
fn by_both(model: &mut LanguageModel, text: &str) -> (Option<Call>, usize) {
    let (found, count) = by_today(model, text);
    if found.is_some() {
        return (found, count);
    }
    let (found, more) = by_tree(model, text);
    (found, count + more)
}

#[test]
#[ignore = "needs the real model"]
fn the_names_can_be_told_apart() {
    let model = real_model();
    let check = |names: Vec<&str>| {
        let mut tokens: Vec<u32> = names.iter().map(|name| model.first_token(name)).collect();
        tokens.sort_unstable();
        tokens.dedup();
        assert_eq!(tokens.len(), names.len(), "{names:?}");
    };
    check(TREE.iter().map(|area| area.name).collect());
    for area in TREE {
        check(area.entries.iter().map(|one| one.name).collect());
        for entry in area.entries {
            if let Then::Values(values) = &entry.then {
                check(values.iter().map(|one| one.name).collect());
            }
        }
    }
}

const WORKERS: usize = 3;

static SLEEP: Sleep = Sleep {
    wait: |_, _| std::thread::yield_now(),
    wake: |_| {},
};

#[test]
#[ignore = "needs the real model, and measures"]
fn a_tree_against_lists() {
    type Way = fn(&mut LanguageModel, &str) -> (Option<Call>, usize);
    let ways: [(&str, Way); 3] = [("both", by_both), ("tree", by_tree), ("today", by_today)];
    let only = std::env::var("WAY").unwrap_or_default();
    let all = match std::env::var("SET").as_deref() {
        Ok("unseen") => UNSEEN,
        _ => SENTENCES,
    };
    // As many as EvolOS uses, so that the seconds mean something.
    POOL.set_sleep(&SLEEP);
    for _ in 0..WORKERS {
        std::thread::spawn(|| POOL.worker_loop());
    }
    while POOL.ready_workers() < WORKERS {
        std::thread::yield_now();
    }
    POOL.activate(WORKERS);
    let mut model = real_model();
    let is_chosen = |way: &(&str, Way)| only.is_empty() || way.0 == only;
    for (name, way) in ways.into_iter().filter(is_chosen) {
        let (mut orders, mut others) = ([0; 3], [0; 2]);
        let (mut count, mut seconds) = ([0; 2], [0.0; 2]);
        for &(text, path) in all {
            // EvolOS does it while nobody writes.
            while model.prepare() {}
            let began = Instant::now();
            let (found, tokens) = way(&mut model, text);
            let group = usize::from(path == NOTHING);
            seconds[group] += began.elapsed().as_secs_f32();
            count[group] += tokens;
            let wanted = match path {
                NOTHING => None,
                path => wanted(path, text),
            };
            let right = is_right(wanted, found, path);
            match path {
                NOTHING => others[usize::from(!right)] += 1,
                _ if right => orders[0] += 1,
                _ => orders[if found.is_none() { 1 } else { 2 }] += 1,
            }
            if !right {
                println!("{name}: {text} => {found:?}, not {path}");
            }
        }
        let [right, missed, wrong] = orders;
        println!("{name}: orders {right} right, {missed} missed, {wrong} wrong");
        println!("{name}: others {} right, {} wrong", others[0], others[1]);
        let sizes = [right + missed + wrong, others[0] + others[1]];
        for (group, what) in ["orders", "others"].into_iter().enumerate() {
            let tokens = count[group] / sizes[group];
            let seconds = seconds[group] / sizes[group] as f32;
            println!("{name}: each of the {what} took {tokens} tokens and {seconds:.1} s");
        }
    }
}
