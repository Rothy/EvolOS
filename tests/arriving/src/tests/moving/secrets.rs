//! Every message between the cells, every line of the log and every file, after all that a
//! person can do with the Wi-Fi of a group.

use std::collections::BTreeSet;

use super::*;
use crate::{End, ModelEvent, Speed, home::holds, kernel::kernel, tests::secrets::join};

const WRONG: &str = "sevenbrownboats";
const PAGE: &str = "Only the person can see the names.";

/// A person asks about the open view, and gets an answer. The model learns this about it.
#[track_caller]
fn ask_model(home: &mut Home, learns: &str) {
    let before = home.pc().wanted.len();
    home.click("Ask about this view");
    home.types("what is this\n");
    let asked = home.pc().wanted[before..].join("\n");
    assert!(asked.contains("Say") && asked.contains(learns), "{asked}");
    home.pass(Duration::from_secs(1));
    let app = &mut home.pc().app;
    app.model(ModelEvent::Text {
        chat: 0,
        text: "A page.".into(),
    });
    app.model(ModelEvent::Done {
        chat: 0,
        end: End::Finished,
        left: 90,
        speed: Speed::default(),
    });
    home.settle();
}

/// Everything goes wrong once, and then right.
fn all_ways() -> Home {
    let mut home = shed();
    join(&mut home, Stick::default());
    choose_for_shed(&mut home, OTHER, Some(WRONG));
    move_three(&mut home, OTHER);
    home.until_told(OTHER);
    ask_model(&mut home, PAGE);
    assert!(matches!(home.until_the_end(2 * TURN), MoveEnd::First(_)));
    open_page(&mut home);
    ask_model(&mut home, PAGE);
    open_page(&mut home);
    home.click("Type the password again");
    home.types(TYPED);
    home.types("\n");
    home.click("Move them");
    assert_eq!(home.until_the_end(3 * TURN), MoveEnd::Done);

    // The one that is in no group.
    open_page(&mut home);
    home.click("Choose a Wi-Fi");
    choose(&mut home, NAME, None);
    home.click("Move it");
    assert_eq!(home.until_the_end(TURN), MoveEnd::Done);
    // The list says it, too.
    home.click("1 of 1 is in it");
    home.wait_for("In \"Harbour\"", 5);
    ask_model(&mut home, "Chosen by Wi-Fi");
    home.pass(Duration::from_secs(60));
    home.assert_all_in(&[0, 1, 2], OTHER, TYPED);
    assert_joined(&home, 3, NAME, PASSWORD);
    home
}

#[test]
fn no_password_gets_anywhere_else() {
    let mut home = all_ways();
    let from = |service: &str, cell| (Some(service.to_string()), cell);
    let keys = from("DeviceWifi", "keys");
    // This computer can join with what is in its file. To the device it goes encrypted.
    let cells: BTreeSet<_> = [keys.clone(), from("WifiKeys", "keys")].into();
    assert_eq!(home.senders_of(PASSWORD), cells);
    for password in [TYPED, WRONG] {
        let cells: BTreeSet<_> = [keys.clone(), from("Keys", "chat")].into();
        let mut senders = home.senders_of(password);
        // What was typed can be for this computer too.
        senders.remove(&from("WifiKeys", "keys"));
        assert_eq!(senders, cells);
    }

    let log = kernel(|kernel| kernel.log.join("\n"));
    assert!(log.contains("moving devices: 3 of 3"), "{log}");
    for password in [PASSWORD, TYPED, WRONG, OLD.1] {
        assert!(!log.contains(password));
        for pc in &mut home.pcs {
            assert!(!pc.sees().contains(password));
            let stick = &pc.stick;
            let files = [&stick.devices, &stick.automation, &stick.unit];
            let mut files = files.into_iter().chain(&stick.keys);
            assert!(!files.any(|file| holds(file, password)));
            let mut lines = pc.told.iter().chain(&pc.wanted);
            assert!(!lines.any(|line| line.contains(password)));
        }
    }
}

/// Only the rules have names: in the list on each stick, and in its copy, which is
/// encrypted on its way.
#[test]
fn no_log_no_model_and_no_automation_gets_the_name_of_a_network() {
    let home = all_ways();
    let log = kernel(|kernel| kernel.log.join("\n"));
    for name in [NAME, OTHER, OLD.0] {
        assert!(!log.contains(name), "{log}");
        for (service, cell) in home.senders_of(name) {
            let service = service.expect("the manager of the cells hears no name");
            let may = [
                "DeviceList",
                "DeviceWifi",
                "Devices",
                "Keys",
                "Serial",
                "WifiKeys",
            ];
            assert!(may.contains(&service.as_str()), "{service} from {cell}");
        }
        for pc in &home.pcs {
            let is_rule = name != OLD.0;
            assert_eq!(holds(&pc.stick.devices, name), is_rule, "{name}");
            assert!(!holds(&pc.stick.automation, name));
            assert!(!holds(&pc.stick.unit, name));
            let lines = pc.told.iter().chain(&pc.wanted);
            let found: Vec<_> = lines.filter(|line| line.contains(name)).collect();
            assert!(found.is_empty(), "{found:?}");
        }
    }
    assert!(home.pcs[0].wanted.len() >= 3, "a model was asked");
}
