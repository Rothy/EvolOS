use evolos_device::PublicKey;
use evolos_elements::{font::Fonts, paint::Shape};
use evolos_protocol::{
    Contact, DeskState, DevicesEvent, DevicesRequest, Key, ManagerInfo, UnitInfo, keys,
};

use crate::{Action, Devices, state::Question};

const CELLAR: PublicKey = PublicKey([1; 32]);
const KITCHEN: PublicKey = PublicKey([2; 32]);
const OFFICE: PublicKey = PublicKey([3; 32]);
const SIZE: (i32, i32) = (1366, 768);
const SMALL: (i32, i32) = (400, 480);
const NEWEST: &str = "Automation cannot run there right now. If this stays for more than a minute, \
                      one of the two needs the newest version of EvolOS, or this one cannot save \
                      it on its stick.";
const NOT_BACK: &str = "Automation cannot run here again right now. If this stays for more than a \
                        minute, this EvolOS cannot save it on its stick.";

/// The cellar is active. All are connected and have the list.
fn unit(me: PublicKey, runs: PublicKey) -> UnitInfo {
    let managers = [(CELLAR, ""), (KITCHEN, "Kitchen"), (OFFICE, "Office")];
    let managers = managers.map(|(key, name)| ManagerInfo {
        key,
        name: name.into(),
        is_active: key == CELLAR,
        is_me: key == me,
        contact: Contact::Connected,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: key == runs,
        can_run_automation: me == CELLAR && key != runs,
    });
    let name = "Home".into();
    UnitInfo {
        name,
        managers: managers.into(),
    }
}

fn show(view: &mut Devices, unit: UnitInfo) {
    view.event(DevicesEvent::Unit(Some(unit)));
}

fn with(unit: UnitInfo) -> Devices {
    let mut view = Devices::default();
    show(&mut view, unit);
    view
}

fn has(view: &mut Devices, action: Action, size: (i32, i32)) -> bool {
    view.view(&mut Fonts::new(), size);
    view.stops.iter().any(|stop| stop.action == action)
}

fn says(view: &mut Devices, text: &str) -> bool {
    let items = view.view(&mut Fonts::new(), (1366, 2000)).into_iter();
    let texts = items.filter_map(|item| match item.shape {
        Shape::Text { text, .. } => Some(text),
        _ => None,
    });
    let all = texts.collect::<Vec<_>>().join(" ");
    let words: Vec<&str> = all.split_whitespace().collect();
    words.join(" ").contains(text)
}

fn press(view: &mut Devices, usage: u8) {
    let key = Key {
        usage,
        ..Key::default()
    };
    let layout = evolos_actions::Layout::Us;
    if let Some(action) = view.key(&mut Fonts::new(), key, layout) {
        view.act(action);
    }
    view.view(&mut Fonts::new(), SIZE);
}

#[test]
fn a_person_runs_automation_on_another_evolos_after_a_question() {
    let mut view = with(unit(CELLAR, CELLAR));
    view.act(Action::AskManager(KITCHEN));
    assert!(!says(&mut view, NEWEST) && !says(&mut view, "Automation runs there"));
    for size in [SIZE, SMALL] {
        assert!(has(&mut view, Action::AskRunThere(KITCHEN), size));
    }
    view.act(Action::AskRunThere(KITCHEN));
    for text in [
        "Run Automation on another EvolOS?",
        "EvolOS Kitchen",
        "You then use the list of your things there, and nowhere else. Questions about what can \
         do harm appear there, too. Your devices stay with this EvolOS, so both have to be \
         switched on.",
        "Run it there",
    ] {
        assert!(says(&mut view, text), "{text}");
    }
    for size in [SIZE, SMALL] {
        assert!(has(&mut view, Action::Agree, size));
    }
    assert_eq!(view.take_effects(), [], "a person has to agree");
    view.act(Action::Agree);
    let run = DevicesRequest::RunAutomation(KITCHEN);
    assert_eq!(view.take_effects(), [run]);
    view.act(Action::Agree);
    assert_eq!(view.take_effects(), [], "only once");
    show(&mut view, unit(CELLAR, KITCHEN));
    assert!(says(&mut view, "Automation runs on Kitchen"));
}

#[test]
fn enter_alone_moves_nothing() {
    for usage in [keys::ENTER, keys::KEYPAD_ENTER, keys::SPACE, keys::ESCAPE] {
        let mut view = with(unit(CELLAR, CELLAR));
        view.act(Action::AskManager(KITCHEN));
        view.act(Action::AskRunThere(KITCHEN));
        view.view(&mut Fonts::new(), SIZE);
        press(&mut view, usage);
        press(&mut view, usage);
        assert_eq!(view.take_effects(), [], "{usage}");
    }
}

#[test]
fn it_comes_back_without_a_question() {
    let mut view = with(unit(CELLAR, KITCHEN));
    view.act(Action::AskManager(KITCHEN));
    let text = "Automation runs there and uses the devices of this EvolOS.";
    assert!(says(&mut view, text));
    assert!(!has(&mut view, Action::AskRunThere(KITCHEN), SIZE));
    for size in [SIZE, SMALL] {
        assert!(has(&mut view, Action::RunHere, size));
    }
    view.act(Action::RunHere);
    let run = DevicesRequest::RunAutomation(CELLAR);
    assert_eq!(view.take_effects(), [run]);
    show(&mut view, unit(CELLAR, CELLAR));
    assert!(!says(&mut view, text));
    view.act(Action::RunHere);
    assert_eq!(view.take_effects(), [], "it runs here already");
}

#[test]
fn it_comes_back_from_a_computer_that_is_broken() {
    let mut unit = unit(CELLAR, KITCHEN);
    unit.managers[1].contact = Contact::None;
    unit.managers[1].has_all = false;
    let mut view = with(unit);
    view.act(Action::AskManager(KITCHEN));
    assert!(has(&mut view, Action::RunHere, SIZE));
    assert!(!has(&mut view, Action::ChangeActive, SIZE));
}

#[test]
fn it_goes_from_one_evolos_to_the_next() {
    let mut view = with(unit(CELLAR, KITCHEN));
    view.act(Action::AskManager(OFFICE));
    assert!(!has(&mut view, Action::RunHere, SIZE));
    view.act(Action::AskRunThere(OFFICE));
    assert!(says(&mut view, "EvolOS Office"));
    view.act(Action::Agree);
    let run = DevicesRequest::RunAutomation(OFFICE);
    assert_eq!(view.take_effects(), [run]);
}

#[test]
fn an_older_evolos_cannot_run_automation_and_the_page_says_why() {
    let mut old = unit(CELLAR, CELLAR);
    old.managers[1].can_run_automation = false;
    let mut view = with(old.clone());
    view.act(Action::AskManager(KITCHEN));
    assert!(says(&mut view, NEWEST));
    assert!(!has(&mut view, Action::AskRunThere(KITCHEN), SIZE));
    assert!(has(&mut view, Action::ChangeActive, SIZE), "as before");
    view.act(Action::AskRunThere(KITCHEN));
    assert_eq!(view.question, Some(Question::Manager(KITCHEN)));
    old.managers[1].contact = Contact::None;
    show(&mut view, old);
    assert!(!says(&mut view, NEWEST), "it only has to be there first");
}

#[test]
fn a_stick_that_fails_keeps_automation_where_it_is() {
    let mut unit = unit(CELLAR, KITCHEN);
    unit.managers[0].can_run_automation = false;
    let mut view = with(unit);
    view.act(Action::AskManager(KITCHEN));
    assert!(says(&mut view, NOT_BACK));
    assert!(!has(&mut view, Action::RunHere, SIZE));
    view.act(Action::RunHere);
    assert_eq!(view.take_effects(), []);
}

/// The other EvolOS goes while the question is open.
#[test]
fn nobody_agrees_to_what_is_not_possible_any_more() {
    let mut view = with(unit(CELLAR, CELLAR));
    view.act(Action::AskManager(KITCHEN));
    view.act(Action::AskRunThere(KITCHEN));
    let mut away = unit(CELLAR, CELLAR);
    away.managers[1].contact = Contact::None;
    away.managers[1].can_run_automation = false;
    show(&mut view, away);
    assert!(!has(&mut view, Action::Agree, SIZE));
    assert!(says(&mut view, "Kitchen is not connected any more."));
    view.act(Action::Agree);
    assert_eq!(view.take_effects(), []);
}

#[test]
fn only_the_computer_with_the_list_moves_automation() {
    for me in [KITCHEN, OFFICE] {
        let mut view = with(unit(me, KITCHEN));
        view.event(DevicesEvent::Desk(DeskState::Open));
        view.act(Action::AskUnit);
        for action in [
            Action::AskRunThere(KITCHEN),
            Action::AskRunThere(OFFICE),
            Action::RunHere,
        ] {
            assert!(!has(&mut view, action, SIZE));
            view.act(action);
            assert_eq!(view.question, Some(Question::Unit));
        }
        assert_eq!(view.take_effects(), []);
    }
}

#[test]
fn every_evolos_shows_who_runs_automation_only_if_it_is_separated() {
    for (me, name) in [
        (CELLAR, "Kitchen"),
        (KITCHEN, "Kitchen (this EvolOS)"),
        (OFFICE, "Kitchen"),
    ] {
        let mut view = with(unit(me, KITCHEN));
        view.act(Action::AskUnit);
        assert!(says(&mut view, &format!("Automation runs on {name}")));
        show(&mut view, unit(me, CELLAR));
        assert!(!says(&mut view, "Automation"));
    }
    let mut view = Devices::default();
    view.act(Action::AskUnit);
    assert!(!says(&mut view, "Automation"), "without a unit");
}

#[test]
fn whoever_removes_an_evolos_learns_that_automation_comes_back() {
    // Somebody at any other computer of the unit can remove it.
    let text = "Automation runs on the computer that keeps your list again";
    for me in [CELLAR, OFFICE] {
        let view = with(unit(me, KITCHEN));
        assert!(view.remove_manager_text(KITCHEN).1.contains(text));
        assert!(!view.remove_manager_text(OFFICE).1.contains(text));
    }
}

/// The kitchen took over the devices, and Automation came along.
fn after_a_change(me: PublicKey) -> UnitInfo {
    let mut unit = unit(me, KITCHEN);
    for one in &mut unit.managers {
        one.is_active = one.key == KITCHEN;
        one.can_run_automation = false;
    }
    unit
}

/// What these questions say is not true any more once that computer keeps the list.
#[test]
fn a_question_ends_once_the_list_is_there() {
    for question in [
        Action::AskRunThere(KITCHEN),
        Action::AskRemoveManager(KITCHEN),
    ] {
        let mut view = with(unit(CELLAR, CELLAR));
        view.act(question);
        show(&mut view, unit(CELLAR, CELLAR));
        assert_ne!(view.question, Some(Question::Unit), "nothing changed");
        show(&mut view, after_a_change(CELLAR));
        assert_eq!(view.question, Some(Question::Unit), "{question:?}");
        assert!(says(&mut view, "Keeps the list now. Connected"));
        assert!(!says(&mut view, "Automation"), "nobody separated it");
        view.act(Action::Agree);
        assert_eq!(view.take_effects(), []);
    }
}

#[test]
fn the_page_of_a_computer_stays_and_says_that_the_list_is_there() {
    let mut view = with(unit(CELLAR, CELLAR));
    view.act(Action::AskManager(KITCHEN));
    assert!(says(&mut view, "This computer keeps the list"));
    assert!(has(&mut view, Action::ChangeActive, SIZE));
    show(&mut view, after_a_change(CELLAR));
    assert_eq!(view.question, Some(Question::Manager(KITCHEN)));
    assert!(says(&mut view, "It keeps the list of your devices"));
    for action in [
        Action::ChangeActive,
        Action::AskRemoveManager(KITCHEN),
        Action::AskRunThere(KITCHEN),
        Action::RunHere,
    ] {
        assert!(!has(&mut view, action, SIZE), "{action:?}");
        view.act(action);
        assert_eq!(view.question, Some(Question::Manager(KITCHEN)));
    }
    assert_eq!(view.take_effects(), []);
}

#[test]
fn a_page_ends_once_its_evolos_left_the_unit() {
    for question in [
        Action::AskManager(KITCHEN),
        Action::AskRunThere(KITCHEN),
        Action::AskRemoveManager(KITCHEN),
    ] {
        let mut view = with(unit(CELLAR, CELLAR));
        view.act(question);
        let mut without = unit(CELLAR, CELLAR);
        without.managers.retain(|one| one.key != KITCHEN);
        show(&mut view, without);
        assert_eq!(view.question, Some(Question::Unit), "{question:?}");
        assert!(!says(&mut view, "Kitchen"));
        view.act(Action::Cancel);
        show(&mut view, unit(CELLAR, CELLAR));
        assert_eq!(view.question, None, "nobody asks it again");

        view.act(question);
        view.event(DevicesEvent::Unit(None));
        assert_eq!(view.question, None, "there is no unit to show");
    }
}

/// While the devices change hands, nobody can move Automation. Neither the stick nor
/// the version is at fault then, and the view cannot tell the reasons apart.
#[test]
fn a_reason_that_may_pass_in_a_moment_says_so() {
    let fixed = |runs| {
        let mut unit = unit(CELLAR, runs);
        for one in &mut unit.managers {
            one.can_run_automation = false;
        }
        unit
    };
    for (runs, text) in [(CELLAR, NEWEST), (KITCHEN, NOT_BACK)] {
        let mut view = with(fixed(runs));
        view.act(Action::AskManager(KITCHEN));
        assert!(says(&mut view, text), "{text}");
    }
    let mut view = with(unit(CELLAR, CELLAR));
    view.act(Action::AskRunThere(KITCHEN));
    assert!(!says(&mut view, NEWEST));
    show(&mut view, fixed(CELLAR));
    assert!(!has(&mut view, Action::Agree, SIZE));
    assert!(says(&mut view, NEWEST), "the question says why, too");
}
