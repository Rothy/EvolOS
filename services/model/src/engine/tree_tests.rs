//! Compares ways for the small model to find what somebody wants: the fixed list of today,
//! and a tree of short questions. See ADR 0079.
//!
//! `WAY` chooses `tree` or `today`, and `SET=unseen` the sentences that nobody prepared for.

use super::{tests::real_model, *};
use evolos_actions::read;
use nr_tensor::parallel::{POOL, Sleep};
use std::{format, println, string::String, time::Instant, vec, vec::Vec};

struct Area {
    name: &'static str,
    about: &'static str,
    does: &'static str,
    entries: &'static [Entry],
}

struct Entry {
    name: &'static str,
    about: &'static str,
    values: Values,
}

/// Each with what somebody says who wants it.
type Values = &'static [(&'static str, &'static str)];

const fn entry(name: &'static str, about: &'static str) -> Entry {
    let values = &[];
    Entry {
        name,
        about,
        values,
    }
}

const fn with(name: &'static str, about: &'static str, values: Values) -> Entry {
    Entry {
        name,
        about,
        values,
    }
}

const NOTHING: &str = "nothing";
const ON_OFF: Values = &[
    ("on", "\"turn it on\", \"an\""),
    ("off", "\"turn it off\", \"aus\", \"stop\""),
];

const TREE: &[Area] = &[
    Area {
        name: "sound",
        about: "how loud this computer is, silence. \"Lauter bitte\", \"it is too quiet\", \"sei still\", \"test the speakers\"",
        does: "changes or tests the sound of the computer",
        entries: &[
            with(
                "volume",
                "makes it louder or quieter. \"Lauter\", \"too loud\", \"volume 60\"",
                &[
                    ("louder", "\"it is too quiet\", \"lauter\""),
                    ("quieter", "\"it is too loud\", \"leiser\""),
                    ("number", "\"volume 60\""),
                ],
            ),
            with(
                "mute",
                "turns the sound off or on again. \"Be silent\", \"Ton aus\", \"Ton wieder an\"",
                &[
                    ("silent", "\"be silent\", \"Ton aus\", \"mute\""),
                    ("audible", "\"Ton wieder an\", \"I want to hear you\""),
                ],
            ),
            entry(
                "test",
                "plays a melody to test the speakers. \"Test the speakers\"",
            ),
        ],
    },
    Area {
        name: "keyboard",
        about: "layout and letters of the keyboard. \"The y and z keys are swapped\", \"deutsche Tastatur\"",
        does: "changes the keyboard layout of the computer",
        entries: &[with(
            "layout",
            "changes the layout of the keyboard",
            &[
                ("us", "American, English"),
                ("german", "with ä, ö and ü, Y and Z are swapped"),
            ],
        )],
    },
    Area {
        name: "clock",
        about: "time zone and time of this computer. \"I live in Paris\", \"the time is wrong\", \"stell die Uhr\"",
        does: "sets the clock or the time zone of the computer",
        entries: &[
            entry(
                "zone",
                "sets the time zone. \"I live in Paris\", \"Zeitzone New York\"",
            ),
            entry(
                "check",
                "gets the right time from the network. \"The time is wrong\", \"stell die Uhr\"",
            ),
        ],
    },
    Area {
        name: "network",
        about: "Wi-Fi, cable, internet, IP address. \"I am offline\", \"connect to my Wi-Fi\", \"neue IP-Adresse\"",
        does: "changes or tests the network connection of the computer",
        entries: &[
            entry(
                "check",
                "tests the connection. \"I am offline\", \"no internet\"",
            ),
            entry(
                "join",
                "connects to a Wi-Fi. \"Connect to Wi-Fi\", \"ins WLAN\"",
            ),
            entry("leave", "disconnects from the Wi-Fi. \"Trenne das WLAN\""),
            entry(
                "automatic",
                "lets the network assign the IP address. \"Use DHCP\"",
            ),
            entry("fixed", "sets a fixed IP address. \"Address 10.0.0.5\""),
        ],
    },
    Area {
        name: "updates",
        about: "new versions of EvolOS. \"Are you up to date?\", \"aktualisiere dich\"",
        does: "looks for updates of the computer or installs them",
        entries: &[
            entry("search", "looks for a new version. \"Are you up to date?\""),
            entry(
                "install",
                "installs the new version. \"Aktualisiere dich jetzt\"",
            ),
            with(
                "automatic",
                "decides whether updates happen by themselves. \"Update every night\", \"ask me before you update\"",
                &[
                    ("on", "\"update every night\""),
                    ("off", "\"ask me before you update\""),
                ],
            ),
        ],
    },
    Area {
        name: "models",
        about: "the AI models that answer. \"Get a better model\", \"use the AI of my other computer\"",
        does: "adds or removes AI models on the computer",
        entries: &[
            entry(
                "find",
                "looks for models in the network. \"Use the AI of my other computer\"",
            ),
            entry("load", "downloads a better model. \"Get a better model\""),
            entry("remove", "deletes a model. \"Remove the large model\""),
        ],
    },
    Area {
        name: "music",
        about: "songs on a stick. \"Play my songs\", \"nächstes Lied\", \"stop the music\"",
        does: "plays or stops music",
        entries: &[
            entry(
                "play",
                "plays a song or goes on. \"Play my songs\", \"weiter\"",
            ),
            entry("pause", "stops the song. \"Stop the music\""),
            entry("next", "plays the next song. \"Nächstes Lied\""),
            entry(
                "previous",
                "plays the song before. \"Zurück zum Lied davor\"",
            ),
        ],
    },
    Area {
        name: "devices",
        about: "lamps, sensors and boards in the house. \"Light off\", \"Heizung an\", \"how humid is it in the bathroom?\", \"add my new board\"",
        does: "shows, switches or measures devices in the house",
        entries: &[
            entry("show", "shows the list of the devices. \"My devices\""),
            with(
                "switch",
                "turns a lamp or an output on or off. \"Light off\", \"Heizung an\"",
                ON_OFF,
            ),
            entry(
                "measure",
                "reads a sensor, such as the temperature. \"How humid is it in the bathroom?\"",
            ),
            entry("pair", "adds a new device. \"Add my new board\""),
        ],
    },
    Area {
        name: "automation",
        about: "what happens by itself, at a time or after a sensor. \"Every morning at seven open the blinds\", \"wenn es dunkel wird, Lampe an\"",
        does: "makes or shows automations in the house",
        entries: &[
            entry(
                "make",
                "makes an automation, for a time or for something that happens. \"Every morning at seven open the blinds\"",
            ),
            entry("show", "shows all automations. \"My automations\""),
            entry("remove", "deletes an automation. \"Lösche die Automation\""),
        ],
    },
    Area {
        name: "tasks",
        about: "the list of what the user has to do for this house. \"What is left to do at home?\", \"I watered the plants\"",
        does: "shows or finishes tasks of the user",
        entries: &[
            entry("show", "shows what is left to do. \"What is left to do?\""),
            entry(
                "finish",
                "says that a task is done. \"I watered the plants\"",
            ),
        ],
    },
    Area {
        name: "tools",
        about: "small programs on the screen, such as a timer or a list. \"I want to keep score\", \"mach mir eine Checkliste\", \"open my calculator\"",
        does: "makes or opens a small tool on the screen",
        entries: &[
            entry(
                "make",
                "makes a new tool. \"I want to keep score\", \"eine Checkliste\"",
            ),
            entry("open", "opens a tool that is there. \"Open my calculator\""),
        ],
    },
    Area {
        name: "computer",
        about: "power, camera, hardware, disks. \"Switch yourself off\", \"Neustart\", \"which processor is this?\", \"open the camera\"",
        does: "restarts the computer, turns it off or shows its hardware or camera",
        entries: &[
            entry("restart", "restarts the computer. \"Neustart\""),
            entry("off", "turns the computer off. \"Switch yourself off\""),
            entry(
                "camera",
                "shows the picture of the camera. \"Open the camera\"",
            ),
            entry(
                "hardware",
                "shows the parts and their drivers. \"Which processor is this?\"",
            ),
            entry(
                "install",
                "puts EvolOS on a disk. \"Put EvolOS on the disk\"",
            ),
            entry("settings", "opens the settings. \"Open the settings\""),
        ],
    },
];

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

/// The actions of today that mean an entry.
fn of_today(name: &str) -> &'static str {
    match name {
        "set_keyboard" => "keyboard layout",
        "set_time_zone" => "clock zone",
        "set_address" => "network fixed",
        "use_automatic_address" => "network automatic",
        "check_network" => "network check",
        "find_models" => "models find",
        "open_settings" => "computer settings",
        "show_hardware" => "computer hardware",
        "make_tool" => "tools make",
        "change_setting" => "sound",
        "restart" => "computer restart",
        "shut_down" => "computer off",
        _ => "?",
    }
}

/// How much was read for the answers: what never changes, and the rest.
#[derive(Default)]
struct Read {
    fixed: usize,
    fresh: usize,
}

impl LanguageModel<'_> {
    /// Reads the question once, and then every text after it. Returns the places of the names,
    /// the likely ones first.
    fn choose(
        &mut self,
        about: &str,
        texts: &[&str],
        names: &[&str],
        read: &mut Read,
    ) -> Vec<Vec<(usize, f32)>> {
        if texts.is_empty() {
            return Vec::new();
        }
        self.turn(true);
        let fixed = self.instructions(about);
        self.context.pos = 0;
        self.read_all(&fixed);
        let mut all = Vec::new();
        for text in texts {
            let mut fresh = Vec::new();
            self.encode_question(text, &mut fresh);
            read.fixed += fixed.len();
            read.fresh += fresh.len();
            self.context.pos = fixed.len();
            self.read_all(&fresh);
            all.push(self.likely(names));
        }
        all
    }

    fn read_all(&mut self, tokens: &[u32]) {
        for part in tokens.chunks(BATCH) {
            self.context.prefill_chunk(part);
        }
    }

    /// The places of the names, the likely ones first. The first token decides, and the names
    /// were chosen so that it can.
    fn likely(&mut self, names: &[&str]) -> Vec<(usize, f32)> {
        let first = |name: &&str| {
            let mut tokens = Vec::new();
            self.tokenizer.encode_text(name, &mut tokens);
            tokens[0]
        };
        let tokens: Vec<u32> = names.iter().map(first).collect();
        let logits = self.context.logits();
        let own: Vec<f32> = tokens.iter().map(|&it| logits[it as usize]).collect();
        let share = |one: f32| 1.0 / own.iter().map(|it| libm::expf(it - one)).sum::<f32>();
        let mut chosen: Vec<_> = own.iter().map(|&one| share(one)).enumerate().collect();
        chosen.sort_by(|one, other| other.1.total_cmp(&one.1));
        chosen
    }
}

fn question(what: &str, lines: &[(&str, &str)]) -> String {
    let lines: Vec<String> = lines
        .iter()
        .map(|(name, about)| format!("{name}: {about}"))
        .collect();
    format!(
        "{what} Answer with one of these words only.\n{}",
        lines.join("\n")
    )
}

const WHAT_AREA: &str = "You control this computer. What does the user want it to change, do or \
    show?";

/// Both checks have to be at least this sure. Chosen with [`SENTENCES`].
const LEAST: f32 = 0.3;

const IS_MEANT: &str = "You check whether a computer understood its user. You read what the user \
    wrote and what the computer would do. Answer with yes or no only.\n\
    \"Lauter bitte\", makes it louder: yes\n\
    \"I am offline\", tests the connection: yes\n\
    \"Write a song about summer\", plays a song: no\n\
    \"Why is the sea so loud?\", makes it louder: no\n\
    \"Is my new board there?\", shows the list of the devices: yes\n\
    \"Play something by the Beatles\", plays a song: yes\n\
    \"I watered the plants\", says that a task is done: yes\n\
    \"Erzähl mir etwas über Lampen\", turns a lamp on or off: no";

/// The likely area, the likely entry in it, and whether that is meant. All that rules could
/// use is printed, so that they can be compared without another run.
fn by_tree(model: &mut LanguageModel, texts: &[&str], read: &mut Read) -> Vec<(String, f32)> {
    let lines: Vec<_> = TREE.iter().map(|area| (area.name, area.about)).collect();
    let names: Vec<&str> = lines.iter().map(|line| line.0).collect();
    let areas = model.choose(&question(WHAT_AREA, &lines), texts, &names, read);
    let mut found = vec![("", "", "", [0.0; 2]); texts.len()];
    let mut values = vec![""; texts.len()];
    for (place, area) in TREE.iter().enumerate() {
        let here: Vec<usize> = (0..texts.len())
            .filter(|&at| areas[at][0].0 == place)
            .collect();
        let what = format!(
            "The user wants something about {}. What exactly?",
            area.name
        );
        let lines: Vec<_> = area
            .entries
            .iter()
            .map(|one| (one.name, one.about))
            .collect();
        let names: Vec<&str> = lines.iter().map(|line| line.0).collect();
        let asked: Vec<&str> = here.iter().map(|&at| texts[at]).collect();
        let entries = model.choose(&question(&what, &lines), &asked, &names, read);
        for (&at, all) in here.iter().zip(&entries) {
            let entry = &area.entries[all[0].0];
            let does = entry.about.split(". ").next().unwrap_or_default();
            found[at] = (area.name, entry.name, does, [areas[at][0].1, all[0].1]);
            if !entry.values.is_empty() {
                let what = format!("The user wrote about this: {does}. What do they want?");
                let lines = entry.values.to_vec();
                let names: Vec<&str> = lines.iter().map(|line| line.0).collect();
                let about = question(&what, &lines);
                let all = model.choose(&about, &[texts[at]], &names, read);
                values[at] = names[all[0][0].0];
            }
        }
    }
    let mut check = |does: &dyn Fn(usize) -> &'static str| {
        let ask = |(at, text): (usize, &&str)| format!("\"{text}\", {}:", does(at));
        let whole: Vec<String> = texts.iter().enumerate().map(ask).collect();
        let whole: Vec<&str> = whole.iter().map(String::as_str).collect();
        let all = model.choose(IS_MEANT, &whole, &["yes", "no"], read);
        let yes =
            |one: &Vec<(usize, f32)>| one.iter().find(|one| one.0 == 0).map_or(0.0, |one| one.1);
        all.iter().map(yes).collect::<Vec<f32>>()
    };
    let is_meant = check(&|at| found[at].2);
    let is_area = check(&|at| TREE[areas[at][0].0].does);
    let mut answers = Vec::new();
    for (at, (text, (area, entry, _, sure))) in texts.iter().zip(&found).enumerate() {
        let (yes, value) = (is_meant[at], values[at]);
        println!(
            "RAW\t{text}\t{:.3}\t{:.3}\t{:.4}\t{yes:.4}\t{area} {entry} {value}",
            sure[0], sure[1], is_area[at]
        );
        answers.push(match yes >= LEAST && is_area[at] >= LEAST {
            true => (format!("{area} {entry} {value}").trim().into(), yes),
            false => (NOTHING.into(), yes),
        });
    }
    answers
}

fn by_today(model: &mut LanguageModel, texts: &[&str], read: &mut Read) -> Vec<(String, f32)> {
    texts
        .iter()
        .map(|text| one_by_today(model, text, read))
        .collect()
}

fn one_by_today(model: &mut LanguageModel, text: &str, count: &mut Read) -> (String, f32) {
    let Some(tokens) = model.turn_to_orders(text) else {
        return (NOTHING.into(), 0.0);
    };
    let mut question = Vec::new();
    model.encode_question(text, &mut question);
    count.fixed += model.actions.len();
    count.fresh += question.len();
    for part in tokens.chunks(BATCH) {
        model.read(part);
    }
    let call = model.marks.map_or(0, |marks| marks[0]);
    let sure = probability(model.context.logits(), call);
    println!("GATE\t{text}\t{sure:.5}");
    if !model.acts() {
        return (NOTHING.into(), sure);
    }
    let mut answer = Vec::new();
    while let Some(bytes) = model.write() {
        answer.extend(bytes);
    }
    let answer = String::from_utf8_lossy(&answer).into_owned();
    match read(&answer) {
        evolos_actions::Answer::Call(call) => (of_today(call.name()).into(), 1.0),
        _ => (format!("? {}", answer.replace(MARK, "")), 1.0),
    }
}

#[test]
#[ignore = "needs the real model"]
fn the_names_can_be_told_apart() {
    let model = real_model();
    let first = |name: &str| {
        let mut tokens = Vec::new();
        model.tokenizer.encode_text(name, &mut tokens);
        tokens[0]
    };
    let check = |names: Vec<String>| {
        let mut tokens: Vec<u32> = names.iter().map(|name| first(name)).collect();
        tokens.sort_unstable();
        tokens.dedup();
        assert_eq!(tokens.len(), names.len(), "{names:?}");
    };
    check(TREE.iter().map(|area| area.name.into()).collect());
    for area in TREE {
        let names = area.entries.iter().map(|one| one.name.into());
        check(names.collect());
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
    type Way = fn(&mut LanguageModel, &[&str], &mut Read) -> Vec<(String, f32)>;
    let ways: [(&str, Way); 2] = [("tree", by_tree), ("today", by_today)];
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
    for (name, way) in ways
        .into_iter()
        .filter(|way| only.is_empty() || way.0 == only)
    {
        let (mut read, began) = (Read::default(), Instant::now());
        let (mut right, mut place, mut wrong, mut missed, mut false_alarms) = (0, 0, 0, 0, 0);
        let texts: Vec<&str> = all.iter().map(|one| one.0).collect();
        let answers = way(&mut model, &texts, &mut read);
        for (&(text, expected), (found, sure)) in all.iter().zip(answers) {
            let two = |it: &str| it.split(' ').take(2).collect::<Vec<_>>().join(" ");
            let is_right = found == expected || (name == "today" && two(expected) == found);
            right += usize::from(is_right);
            place += usize::from(two(expected) == two(&found));
            missed += usize::from(expected != NOTHING && found == NOTHING);
            false_alarms += usize::from(expected == NOTHING && found != NOTHING);
            let is_wrong = expected != NOTHING && found != NOTHING && !is_right;
            wrong += usize::from(is_wrong);
            if !is_right {
                println!("{name}: {text} => {found} ({sure:.2}), not {expected}");
            }
        }
        let count = all.len();
        let seconds = began.elapsed().as_secs_f32();
        println!(
            "{name}: {right} of {count} right, {place} at the right place, {wrong} wrong, \
             {missed} missed, {false_alarms} false alarms, {seconds:.0} s, per sentence {} \
             tokens that never change and {} others",
            read.fixed / count,
            read.fresh / count
        );
    }
}
