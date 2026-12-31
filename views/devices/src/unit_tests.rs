use core::time::Duration;
use evolos_device::PublicKey;
use evolos_elements::font::Fonts;
use evolos_protocol::{
    ChangeProblem, Changing, Choice, Contact, DeskState, DeviceProblem, DevicesEvent,
    DevicesRequest, JoinProblem, Joining, ManagerInfo, RemoteChoice, UnitInfo,
};

use crate::{Action, Devices, Field, state::Question};

fn named(name: &str) -> DevicesEvent {
    with_managers(name, [manager(1, "")].into())
}

pub(crate) fn with_managers(name: &str, managers: Vec<ManagerInfo>) -> DevicesEvent {
    let name = name.into();
    DevicesEvent::Unit(Some(UnitInfo { name, managers }))
}

/// The first one is active, and is this EvolOS.
pub(crate) fn manager(number: u8, name: &str) -> ManagerInfo {
    ManagerInfo {
        key: PublicKey([number; 32]),
        name: name.into(),
        is_active: number == 1,
        is_me: number == 1,
        contact: Contact::None,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: number == 1,
        can_run_automation: false,
    }
}

fn passive() -> DevicesEvent {
    let mut managers = Vec::from([manager(1, ""), manager(2, "Kitchen")]);
    managers[0].is_me = false;
    managers[1].is_me = true;
    with_managers("Home", managers)
}

fn actions(view: &mut Devices) -> Vec<Action> {
    view.view(&mut Fonts::new(), (1366, 768));
    view.stops.iter().map(|stop| stop.action).collect()
}

#[test]
fn whether_devices_can_be_changed_is_not_who_keeps_the_list() {
    let mut view = Devices::default();
    let now = |view: &Devices| (view.desk(), view.can_change(), view.keeps_list());
    assert_eq!(now(&view), (DeskState::Here, true, true));
    view.event(named("Home"));
    assert_eq!(now(&view), (DeskState::Here, true, true));
    view.event(passive());
    assert_eq!(now(&view), (DeskState::Here, false, false));
    for (desk, can_change) in [
        (DeskState::Asking, true),
        (DeskState::Open, true),
        (DeskState::Away, false),
        (DeskState::Older, false),
        (DeskState::Newer, false),
    ] {
        view.event(DevicesEvent::Desk(desk));
        assert_eq!(now(&view), (desk, can_change, false));
    }
    view.lost();
    assert_eq!(now(&view), (DeskState::Here, true, true));
}

#[test]
fn a_person_starts_a_unit_with_a_name() {
    let mut view = Devices::default();
    assert!(
        actions(&mut view).contains(&Action::AskUnit),
        "also without a device"
    );
    view.act(Action::AskUnit);
    assert_eq!(view.focus, Some(Action::Write(Field::Unit)));
    assert!(!actions(&mut view).contains(&Action::EndUnit));
    view.act(Action::Save);
    assert_eq!(view.take_effects(), []);
    assert!(view.draft.problem.contains("Write a name"));

    view.draft.unit.set(" Zuhause ");
    view.act(Action::Save);
    assert_eq!(
        view.take_effects(),
        [DevicesRequest::StartUnit("Zuhause".into())]
    );
    view.act(Action::Save);
    assert_eq!(view.take_effects(), [], "only once");
    assert!(view.question.is_some(), "until the service has it");
    view.event(named("Zuhause"));
    assert_eq!(view.question, None);
    assert!(view.has_any(), "a unit without devices can be seen too");
}

#[test]
fn a_unit_that_could_not_start_says_so() {
    let mut view = Devices::default();
    view.act(Action::AskUnit);
    view.draft.unit.set("Home");
    view.act(Action::Save);
    view.event(DevicesEvent::Unit(None));
    assert!(view.question.is_some() && view.draft.problem.contains("random"));
}

#[test]
fn a_unit_gets_another_name_or_ends() {
    let mut view = Devices::default();
    view.event(named("Home"));
    view.act(Action::EndUnit);
    assert_eq!(view.take_effects(), [], "only in its dialog");
    view.act(Action::AskUnit);
    assert_eq!(view.draft.unit.text(), "Home");
    assert!(actions(&mut view).contains(&Action::EndUnit));
    view.draft.unit.set("Workshop");
    view.act(Action::Save);
    assert_eq!(
        view.take_effects(),
        [DevicesRequest::RenameUnit("Workshop".into())]
    );
    view.event(named("Workshop"));
    view.act(Action::AskUnit);
    view.act(Action::EndUnit);
    assert_eq!(view.take_effects(), [DevicesRequest::EndUnit]);
    assert_eq!(view.question, None);
    view.lost();
    assert!(view.unit.is_none(), "a new service tells it again");
}

#[test]
fn the_unit_stays_when_a_device_goes() {
    let mut view = Devices::default();
    view.event(named("Home"));
    view.event(DevicesEvent::Removed(PublicKey([1; 32])));
    assert!(view.unit.is_some());
}

#[test]
fn a_person_joins_a_unit_and_compares_the_digits() {
    let mut view = Devices::default();
    view.act(Action::AskUnit);
    assert!(actions(&mut view).contains(&Action::FindUnits));
    view.act(Action::FindUnits);
    assert_eq!(view.take_effects(), [DevicesRequest::FindUnits]);
    assert!(
        !actions(&mut view).contains(&Action::FindUnits),
        "one search"
    );
    for (id, name) in [([1; 16], "Home"), ([2; 16], "Office")] {
        let name = name.into();
        view.event(DevicesEvent::UnitFound { id, name });
    }
    view.event(DevicesEvent::UnitsSearched);
    let shown = actions(&mut view);
    assert!(shown.contains(&Action::Join(0)) && shown.contains(&Action::Join(1)));
    assert!(shown.contains(&Action::FindUnits));
    view.act(Action::Join(1));
    assert_eq!(view.take_effects(), [DevicesRequest::JoinUnit([2; 16])]);

    view.act(Action::SameDigits);
    assert_eq!(view.take_effects(), [], "there are none yet");
    view.event(DevicesEvent::Joining(Joining::Digits(42)));
    assert!(actions(&mut view).contains(&Action::SameDigits));
    assert_eq!(
        view.focus,
        Some(Action::Cancel),
        "nobody agrees by accident"
    );
    view.act(Action::SameDigits);
    assert_eq!(view.take_effects(), [DevicesRequest::SameDigits]);
    view.event(DevicesEvent::Joining(Joining::OtherScreen));
    assert!(!actions(&mut view).contains(&Action::SameDigits));
    view.event(passive());
    view.event(DevicesEvent::Joining(Joining::Joined));
    let shown = actions(&mut view);
    assert!(shown.contains(&Action::LeaveUnit));
    for action in [Action::EndUnit, Action::Save, Action::AskAllow] {
        assert!(!shown.contains(&action), "{action:?}");
    }
    assert_eq!(view.take_effects(), []);
    view.act(Action::EndUnit);
    view.act(Action::Save);
    assert_eq!(view.take_effects(), [], "only the one with the list can");
    view.act(Action::LeaveUnit);
    assert_eq!(view.take_effects(), [DevicesRequest::LeaveUnit]);
}

#[test]
fn closing_the_dialog_stops_joining() {
    let mut view = Devices::default();
    view.event(named("Home"));
    for joining in [Joining::Allowed, Joining::Digits(7), Joining::OtherScreen] {
        view.act(Action::AskAllow);
        view.act(Action::Save);
        assert_eq!(view.take_effects(), [], "without a name");
        view.draft.unit.set("Kitchen");
        view.act(Action::Save);
        let allow = DevicesRequest::AllowJoin("Kitchen".into());
        assert_eq!(view.take_effects(), [allow]);
        view.event(DevicesEvent::Joining(joining));
        view.act(Action::Cancel);
        assert_eq!(view.take_effects(), [DevicesRequest::StopJoining]);
        // What still arrives opens nothing.
        view.event(DevicesEvent::Joining(Joining::Digits(8)));
        assert_eq!(view.question, None);
    }
    view.act(Action::AskAllow);
    view.draft.unit.set("Kitchen");
    view.act(Action::Save);
    view.take_effects();
    let failed = Joining::Failed(JoinProblem::TimedOut);
    view.event(DevicesEvent::Joining(failed));
    assert!(actions(&mut view).contains(&Action::AskAllow));
    view.act(Action::Cancel);
    assert_eq!(view.take_effects(), [], "it is over already");
}

#[test]
fn an_evolos_with_a_unit_cannot_join_another_one() {
    let mut view = Devices::default();
    view.event(named("Home"));
    view.act(Action::FindUnits);
    assert_eq!(view.take_effects(), []);
    let shown = actions(&mut view);
    assert!(!shown.contains(&Action::FindUnits));
}

#[test]
fn a_manager_is_removed_after_a_question() {
    let mut view = Devices::default();
    let managers = [manager(1, ""), manager(2, "Kitchen")];
    view.event(with_managers("Home", managers.into()));
    view.act(Action::AskUnit);
    let kitchen = PublicKey([2; 32]);
    let open = Action::AskManager;
    let shown = actions(&mut view);
    assert!(shown.contains(&open(kitchen)) && !shown.contains(&open(PublicKey([1; 32]))));
    view.act(open(kitchen));
    assert!(actions(&mut view).contains(&Action::AskRemoveManager(kitchen)));
    view.act(Action::AskRemoveManager(kitchen));
    assert_eq!(view.take_effects(), []);
    assert!(view.remove_manager_text(kitchen).0.contains("Kitchen"));
    view.act(Action::Agree);
    assert_eq!(
        view.take_effects(),
        [DevicesRequest::RemoveManager(kitchen)]
    );
}

#[test]
fn a_person_gives_the_list_to_another_computer() {
    let mut view = Devices::default();
    let kitchen = PublicKey([2; 32]);
    let managers = |contact| {
        let mut other = manager(2, "Kitchen");
        other.contact = contact;
        with_managers("Home", [manager(1, ""), other].into())
    };
    view.event(managers(Contact::None));
    view.act(Action::AskUnit);
    view.act(Action::AskManager(kitchen));
    let shown = actions(&mut view);
    assert!(!shown.contains(&Action::ChangeActive), "it is not there");
    view.event(managers(Contact::Connected));
    assert!(actions(&mut view).contains(&Action::ChangeActive));
    view.act(Action::ChangeActive);
    let change = DevicesRequest::ChangeActive(kitchen);
    assert_eq!(view.take_effects(), [change]);
    view.act(Action::ChangeActive);
    assert_eq!(view.take_effects(), [], "only once");
    view.event(DevicesEvent::Changing(Changing::Failed(
        ChangeProblem::NotReady,
    )));
    assert_eq!(actions(&mut view), [Action::AskUnit]);
    view.act(Action::AskManager(kitchen));
    view.act(Action::ChangeActive);
    view.event(passive());
    view.event(DevicesEvent::Changing(Changing::Done));
    assert!(actions(&mut view).contains(&Action::AskTakeOver));
}

#[test]
fn whoever_takes_over_asks_the_other_one_only_if_it_is_there() {
    let me = DevicesRequest::ChangeActive(PublicKey([2; 32]));
    for (contact, request) in [
        (Contact::Connected, me),
        (Contact::None, DevicesRequest::TakeOver),
        (Contact::Lost(Duration::ZERO), DevicesRequest::TakeOver),
    ] {
        let mut view = Devices::default();
        let mut unit = passive();
        if let DevicesEvent::Unit(Some(unit)) = &mut unit {
            unit.managers[0].contact = contact;
        }
        view.event(unit);
        view.act(Action::ChangeActive);
        assert_eq!(view.take_effects(), [], "a person has to be asked");
        view.ask_take_over();
        assert!(actions(&mut view).contains(&Action::ChangeActive));
        view.act(Action::ChangeActive);
        assert_eq!(view.take_effects(), [request]);
    }
    let mut view = Devices::default();
    view.event(named("Home"));
    view.act(Action::AskTakeOver);
    assert!(!actions(&mut view).contains(&Action::ChangeActive));
}

/// The line under the name of a manager has no room for more.
#[test]
fn a_manager_says_in_one_short_line_when_it_was_there() {
    let mut view = Devices::default();
    view.now = Duration::from_secs(12 * 60);
    let state = |contact, is_active| {
        let mut other = manager(2, "Kitchen");
        (other.contact, other.is_active) = (contact, is_active);
        view.manager_state(&other)
    };
    let lost = Contact::Lost(Duration::ZERO);
    for (contact, is_active, text) in [
        (Contact::None, true, "Keeps the list now. Not reached yet"),
        (Contact::None, false, "Not reached yet"),
        (
            lost,
            true,
            "Keeps the list now. Last contact: 12 minutes ago",
        ),
        (lost, false, "Last contact: 12 minutes ago"),
        (Contact::Connected, true, "Keeps the list now. Connected"),
        (Contact::Connected, false, "Connected. Has the whole list"),
    ] {
        assert_eq!(state(contact, is_active), text);
    }
}

/// Only the one with the list has a line to each of them.
#[test]
fn another_computer_says_nothing_about_a_third_one() {
    let mut view = Devices::default();
    view.event(passive());
    view.event(DevicesEvent::Desk(DeskState::Open));
    assert_eq!(view.manager_state(&manager(3, "Attic")), "");
    let mut me = manager(2, "Kitchen");
    me.is_me = true;
    assert_eq!(view.manager_state(&me), "");
    let mut keeper = manager(1, "");
    (keeper.is_me, keeper.contact) = (false, Contact::Connected);
    assert_eq!(view.manager_state(&keeper), "Keeps the list now. Connected");
}

/// A unit comes for many reasons, and only one of them is that the name was saved.
#[test]
fn a_new_name_of_the_unit_is_saved_only_if_the_answer_has_it() {
    let mut view = Devices::default();
    view.event(passive());
    view.event(DevicesEvent::Desk(DeskState::Open));
    view.act(Action::AskUnit);
    assert!(actions(&mut view).contains(&Action::Save));
    view.draft.unit.set("Workshop");
    view.event(passive());
    assert_eq!(view.draft.unit.text(), "Workshop", "nobody types it again");
    view.act(Action::Save);
    let rename = DevicesRequest::RenameUnit("Workshop".into());
    assert_eq!(view.take_effects(), [rename]);
    view.event(passive());
    assert_eq!(view.question, Some(Question::Unit), "it is not saved yet");
    assert!(!actions(&mut view).contains(&Action::Save));

    let problem = DeviceProblem::LineEnded;
    view.event(DevicesEvent::NotTaken {
        device: None,
        problem,
    });
    assert!(view.draft.problem.contains("nobody knows whether"));
    assert!(actions(&mut view).contains(&Action::Save), "once more");
    assert_eq!(view.draft.unit.text(), "Workshop");
    view.act(Action::Save);
    view.take_effects();
    let mut unit = passive();
    if let DevicesEvent::Unit(Some(unit)) = &mut unit {
        unit.name = "Workshop".into();
    }
    view.event(unit);
    assert_eq!(view.question, None);
}

/// The other computer has nothing new to say then, so nobody would end the waiting.
#[test]
fn whoever_saves_the_same_name_of_the_unit_waits_for_nothing() {
    for name in ["Home", " Home "] {
        for (unit, desk) in [
            (passive(), DeskState::Open),
            (named("Home"), DeskState::Here),
        ] {
            let mut view = Devices::default();
            view.event(unit);
            view.event(DevicesEvent::Desk(desk));
            view.act(Action::AskUnit);
            view.draft.unit.set(name);
            view.act(Action::Save);
            assert_eq!(view.take_effects(), [], "{name:?}, {desk:?}");
            assert_eq!(view.question, None, "{name:?}, {desk:?}");
        }
    }
}

/// Whoever allowed it sees the other one join, also on a computer without the list.
#[test]
fn who_has_joined_does_not_depend_on_the_list() {
    let known = DevicesEvent::Remote {
        choice: RemoteChoice::new(Choice::Never, Choice::Never),
        was_asked: false,
        can_save: true,
    };
    for (allows, text) in [
        (true, "The other computer belongs to Home now."),
        (false, "This computer belongs to Home now."),
    ] {
        let mut view = Devices::default();
        view.has_allowed = allows;
        view.joining = Some(Joining::Connecting);
        view.question = Some(Question::Meeting);
        view.event(passive());
        view.event(known.clone());
        view.event(DevicesEvent::Joining(Joining::Joined));
        let shown = crate::wifi_tests::texts(&mut view);
        assert!(shown.contains(text), "{shown}");
    }
}

#[test]
fn a_manager_that_was_away_says_what_got_lost() {
    let mut view = Devices::default();
    view.event(passive());
    let lost = ["Garage".into()].into();
    view.event(DevicesEvent::Overruled { lost, more: 3 });
    assert!(view.question.is_some(), "a person has to see it");
    assert!(view.overruled.contains("Garage") && view.overruled.contains(": 3."));
    view.act(Action::Cancel);
    view.act(Action::AskUnit);
    assert_eq!(view.overruled, "", "once is enough");
}

#[test]
fn a_device_says_whether_it_knows_the_unit() {
    use crate::words::standing;
    use evolos_protocol::Standing;

    assert_eq!(standing(Standing::Unknown), None);
    for (state, text) in [
        (Standing::Fine, "Knows"),
        (Standing::NeedsCable, "USB"),
        (Standing::Other, "another"),
        (Standing::NoRoom, "room"),
    ] {
        assert!(standing(state).unwrap().contains(text));
    }
}
