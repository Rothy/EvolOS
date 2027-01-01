use super::*;

/// What the slow model of a PC reads in a few seconds.
const LONGEST: usize = 500;

fn names(question: &str) -> Vec<&'static str> {
    find(question).iter().map(|topic| topic.name).collect()
}

#[test]
fn every_file_is_a_short_topic() {
    assert!(FILES.len() > 20);
    for (name, file) in FILES {
        let topic = Topic::read(name, file)
            .unwrap_or_else(|| panic!("topics/{name}.md does not look like the others"));
        let length = plain(topic.text).len();
        assert!(length <= LONGEST, "topics/{name}.md has {length} bytes");
        assert_eq!(topic.text.matches("**").count() % 2, 0, "{name}");
        assert_eq!(topic.text.matches('`').count() % 2, 0, "{name}");
    }
}

#[test]
fn every_search_term_finds_its_topic() {
    for topic in topics() {
        for term in list(topic.search) {
            let is_exact = term.starts_with('"');
            assert_eq!(is_exact, term.len() > 1 && term.ends_with('"'), "{term}");
            assert!(is_exact || !words(term).is_empty(), "{term}");
            let names = names(term);
            assert!(names.contains(&topic.name), "{term} finds {names:?}");
        }
    }
}

#[test]
fn questions_about_this_computer_find_their_topic() {
    for (question, expected) in [
        ("What can you do?", "what-it-can-do"),
        ("Was kannst du?", "what-it-can-do"),
        ("What is EvolOS?", "evolos"),
        ("Who are you?", "evolos"),
        ("Can you build an app for me?", "tools"),
        ("How do I change the layout of my keyboard?", "keyboard"),
        (
            "My keyboard types z instead of y. What can I do?",
            "keyboard",
        ),
        ("Wie ändere ich die Zeitzone?", "time"),
        ("How do I play music?", "music"),
        ("Kann ich hier Musik abspielen?", "music"),
        ("Does EvolOS know MP3 files?", "music"),
        ("How do I install the music player?", "parts"),
        ("Wie kann ich Musik deinstallieren?", "parts"),
        ("What can I install here?", "parts"),
        ("Which model are you?", "model"),
        ("How do I get a better model?", "model"),
        ("Can I use Ollama?", "other-models"),
        ("Can I use Mistral?", "cloud"),
        ("Where do I put my API key?", "cloud"),
        ("Wohin kommt mein API Schlüssel?", "cloud"),
        ("Does it have wifi?", "network"),
        ("I have a new router. What about my sensors?", "device-wifi"),
        ("Mein Sensor findet das WLAN nicht mehr", "device-wifi"),
        (
            "How do I move my devices to another wifi?",
            "wifi-of-groups",
        ),
        (
            "Kann ich ein WLAN für alle Geräte festlegen?",
            "wifi-of-groups",
        ),
        ("Can I set another Wi-Fi for the garage?", "wifi-of-groups"),
        ("How do I set a static IP?", "network"),
        ("How do I pair a device?", "devices"),
        ("Wie kann ich ein Gerät koppeln?", "devices"),
        ("Can EvolOS measure the voltage of a contact?", "helper"),
        ("Wie kann ich mit EvolOS eine Spannung messen?", "helper"),
        ("Where do I see all my switches?", "automation"),
        ("Wo sehe ich alle Kontakte?", "automation"),
        ("Can you warn me when my freezer gets warm?", "sensors"),
        ("How do I turn all lights off at once?", "groups"),
        ("Sag mir, wenn ein Fenster offen ist", "groups"),
        (
            "Sag mir Bescheid, bevor der Gefrierschrank auftaut",
            "sensors",
        ),
        ("How do I turn off an alert?", "sensors"),
        ("Where do I see my open tasks?", "tasks"),
        ("Wie schließe ich eine Aufgabe?", "tasks"),
        ("How do I make a new automation?", "make-automation"),
        (
            "Wie lege ich eine neue Automatisierung an?",
            "make-automation",
        ),
        ("Can EvolOS remind me of something?", "remind-me"),
        ("Kannst du mich an etwas erinnern?", "remind-me"),
        ("How do I get a notification?", "remind-me"),
        ("How do I make a second net?", "nets"),
        ("Wie kommt ein Gerät ins Netz?", "nets"),
        ("What switches my light?", "net"),
        ("Which lamps are still on?", "now"),
        ("Ist noch ein Fenster offen?", "now"),
        ("How do I see only the lamps?", "room-views"),
        ("Wie kann ich eine Ansicht speichern?", "room-views"),
        ("How do I end kiosk mode?", "kiosk-mode"),
        ("Can a tablet show only one view?", "kiosk-mode"),
        ("Wie beende ich den Kioskmodus?", "kiosk-mode"),
        ("Can I run automation on another EvolOS?", "run-automation"),
        ("The PC with automation is broken", "run-automation"),
        ("Auf welchem PC läuft Automation?", "run-automation"),
        ("Can one device switch another device?", "devices-together"),
        ("Wie kann ich zwei Geräte verbinden?", "devices-together"),
        ("How do I start a unit?", "units"),
        ("What is an active manager?", "units"),
        ("How can a second EvolOS join my unit?", "join-a-unit"),
        (
            "How can this PC take over my devices?",
            "change-the-manager",
        ),
        ("The active manager is broken", "change-the-manager"),
        (
            "How do I restart another computer of my unit?",
            "other-computers",
        ),
        (
            "Can I update the other computer from here?",
            "other-computers",
        ),
        ("Is there remote access?", "other-computers"),
        ("Kann ich einen anderen PC neu starten?", "other-computers"),
        (
            "Can I see the screen of the other computer?",
            "other-screens",
        ),
        ("Is there a remote desktop?", "other-screens"),
        ("Can I operate another computer from here?", "operate"),
        (
            "How do I use the mouse and keyboard of another computer?",
            "operate",
        ),
        ("Wie kann ich einen anderen PC bedienen?", "operate"),
        ("Who sees my screen?", "other-screens"),
        ("Kann ich meinen Bildschirm teilen?", "other-screens"),
        ("Wer sieht meinen Bildschirm?", "other-screens"),
        ("How do I change a pin of my device?", "device-page"),
        ("Wie kann ich mein Gerät umbenennen?", "device-page"),
        (
            "How do I install new firmware on my device?",
            "device-firmware",
        ),
        ("Bekommt mein Gerät neue Firmware?", "device-firmware"),
        ("Is my graphics card supported?", "hardware"),
        ("Can I use my webcam?", "camera"),
        ("Wie öffne ich die Kamera?", "camera"),
        ("Can you build a driver for my scanner?", "build-a-driver"),
        ("Wie kann ich einen Treiber bauen?", "build-a-driver"),
        ("What can I do with an old device?", "old-devices"),
        ("Kann ich mein altes Gerät wiederverwenden?", "old-devices"),
        ("How do I load a driver for my scanner?", "load-a-driver"),
        ("Kann ich einen Treiber installieren?", "load-a-driver"),
        ("How do I install EvolOS on my hard disk?", "stick"),
        ("Can I remove the USB stick now?", "stick"),
        ("How do I turn off this computer?", "power"),
        ("Where are the settings on this PC?", "setup"),
        ("Can I save this chat?", "saving"),
        ("Who can see my data?", "privacy"),
        ("Can I share the tool with others?", "sharing"),
        ("Do I need a GitHub account?", "sharing"),
        ("Wie kann ich das Tool teilen?", "sharing"),
        ("Can you delete my files?", "ai-rights"),
        ("Can I install apps?", "programs"),
        ("Is there a browser?", "web"),
        ("How do I open a website?", "web"),
        ("Wie öffne ich eine Webseite?", "web"),
        ("What happens if a cell crashes?", "cells"),
        ("What do I do if EvolOS freezes?", "cells"),
        ("Was mache ich, wenn EvolOS hängt?", "cells"),
        ("How do I start a new chat?", "chat"),
        ("How do I update EvolOS?", "update"),
        ("How can I contribute to EvolOS?", "help"),
        ("Does EvolOS run on my old laptop?", "requirements"),
    ] {
        let names = names(question);
        assert!(names.contains(&expected), "{question} finds {names:?}");
    }
}

#[test]
fn questions_about_the_world_find_nothing() {
    for question in [
        "",
        "?!",
        "Hello",
        "What is the capital of France?",
        "How do I boil an egg?",
        "Who invented the keyboard?",
        "What is a mechanical keyboard?",
        "My keyboard is dirty, any tips?",
        "Tell me a joke about computers",
        "Can you explain photosynthesis?",
        "What does a router do?",
        "Write a short poem about the night sky",
        "Give me three ideas for a rainy afternoon",
        "How do I change a tire?",
        "What should I cook today?",
        "Is time travel possible?",
        "Was ist die Hauptstadt von Italien?",
        "Write a song about the sea",
        "What is classical music?",
        "How many cells does a human have?",
        "Who holds the power in a democracy?",
        "What does a fashion model earn?",
        "Why is this cloud so dark?",
        "What time does the sun set?",
        "What is a neural network model?",
        "Write an excellent birthday speech",
        "Who reads Shakespeare today?",
        "How do I keep my windows clean?",
        "This PC is so loud",
        "This computer is so loud",
        "How do I share a pizza among five people?",
        "Should I buy shares?",
        "What is the unit of electric power?",
        "Convert this to metric units",
        "Who built the first computer?",
        "My remote control needs a new battery",
        "Is a movie better on a large screen?",
    ] {
        let names = names(question);
        assert!(names.is_empty(), "{question} finds {names:?}");
        assert!(facts(question).is_none());
    }
}

#[test]
fn models_get_no_markdown() {
    let facts = facts("How do I change the keyboard layout?").unwrap();
    assert!(facts.contains("select Keyboard.") && facts.contains("\"Switch the keyboard to US\""));
    assert!(!facts.contains("**") && !facts.contains('`') && !facts.contains("Search"));
}

/// The AI answers from here, so what a person can do on a page has to be here.
#[test]
fn it_says_how_two_devices_work_together() {
    let question = "How can a button on one device switch a lamp on another device?";
    let found = find(question);
    let says = |topic: &Topic| topic.text.contains("Use something of another device");
    assert!(found.iter().any(says), "found {:?}", names(question));
    assert!(topics().any(|topic| says(&topic)), "no topic at all");
}
