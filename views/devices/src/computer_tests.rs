use alloc::{format, string::String, vec, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_elements::{font::Fonts, paint::Shape};
use evolos_protocol::{
    Choice, Contact, DeskState, DevicesEvent, DevicesRequest, LEVEL_OF_HANDS, LEVEL_OF_SCREEN,
    ManagerInfo, PcOrder, PcSays, PcState, RemoteChoice, RemoteRefusal, UnitInfo, UpdateProblem,
    UpdateState,
};

use crate::{Action, Devices, state::Question};

const SIZE: (i32, i32) = (1366, 768);
const FIRST: PublicKey = PublicKey([1; 32]);
const KITCHEN: PublicKey = PublicKey([2; 32]);
const STUDY: PublicKey = PublicKey([3; 32]);
const INSTALL: Action = Action::Order(PcOrder::Install);
const RESTART: Action = Action::Order(PcOrder::Restart);

fn unit(me: PublicKey) -> DevicesEvent {
    let manager = |key, name: &str| ManagerInfo {
        key,
        name: name.into(),
        is_active: key == FIRST,
        is_me: key == me,
        contact: Contact::Connected,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: key == FIRST,
        can_run_automation: false,
    };
    DevicesEvent::Unit(Some(UnitInfo {
        name: "Home".into(),
        managers: vec![
            manager(FIRST, ""),
            manager(KITCHEN, "Kitchen"),
            manager(STUDY, "Study"),
        ],
    }))
}

fn state(update: UpdateState, seconds: u32) -> PcState {
    PcState {
        update,
        failed: vec![],
        seconds,
        comes_back: true,
    }
}

fn available() -> UpdateState {
    UpdateState::Available {
        version: "0.8.0".into(),
        bytes: 12_000_000,
    }
}

fn says(key: PublicKey, operate: Choice, state: impl Into<Option<PcState>>) -> DevicesEvent {
    DevicesEvent::Pc {
        key,
        says: Ok(PcSays {
            version: "0.7.0".into(),
            level: 1,
            choice: RemoteChoice::new(operate, operate),
            state: state.into(),
        }),
    }
}

fn refuses(refusal: RemoteRefusal) -> DevicesEvent {
    DevicesEvent::Pc {
        key: KITCHEN,
        says: Err(refusal),
    }
}

fn ordered(order: PcOrder, result: Result<(), RemoteRefusal>) -> DevicesEvent {
    DevicesEvent::Ordered {
        to: KITCHEN,
        order,
        result,
    }
}

/// The page of the kitchen is open at this EvolOS.
fn at(me: PublicKey, event: DevicesEvent) -> Devices {
    let mut view = Devices::default();
    view.tick(Duration::from_secs(1000));
    view.set_shown(true);
    view.event(unit(me));
    view.act(Action::AskManager(KITCHEN));
    view.take_effects();
    view.event(event);
    view
}

fn wait(view: &mut Devices, seconds: u64) {
    view.tick(view.now + Duration::from_secs(seconds));
}

fn text(view: &mut Devices) -> String {
    let items = view.view(&mut Fonts::new(), SIZE);
    let texts = items.iter().filter_map(|item| match &item.shape {
        Shape::Text { text, .. } => Some(text.as_str()),
        _ => None,
    });
    let all = texts.collect::<Vec<_>>().join(" ");
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has(view: &mut Devices, action: Action) -> bool {
    view.view(&mut Fonts::new(), SIZE);
    view.stops.iter().any(|stop| stop.action == action)
}

#[test]
fn every_manager_sees_how_every_other_one_is() {
    for (me, others) in [(FIRST, [KITCHEN, STUDY]), (STUDY, [FIRST, KITCHEN])] {
        let mut view = Devices::default();
        view.set_shown(true);
        view.event(unit(me));
        if me != FIRST {
            view.event(DevicesEvent::Desk(DeskState::Open));
        }
        view.act(Action::AskUnit);
        assert!(!has(&mut view, Action::AskManager(me)));
        view.act(Action::AskManager(me));
        assert_eq!(view.question, Some(Question::Unit));
        for key in others {
            view.act(Action::AskUnit);
            assert!(has(&mut view, Action::AskManager(key)));
            view.act(Action::AskManager(key));
            assert_eq!(view.take_effects(), [DevicesRequest::WatchPc(Some(key))]);
            assert!(text(&mut view).contains("Asking this computer how it is."));
            assert!(!has(&mut view, RESTART), "nobody knows whether it may");
            view.event(says(key, Choice::Always, state(available(), 3 * 86_400)));
            let text = text(&mut view);
            for part in [
                "Version 0.7.0, running for 3 days. All parts work. There is a new version, 0.8.0.",
                "Install 0.8.0",
            ] {
                assert!(text.contains(part), "{text}");
            }
            // Whoever keeps the list has to give it away first.
            assert_eq!(has(&mut view, Action::AskRemoveManager(key)), key != FIRST);
            view.event(unit(me));
            assert_eq!(view.question, Some(Question::Manager(key)), "it stays");
            for (action, order) in [(INSTALL, PcOrder::Install), (RESTART, PcOrder::Restart)] {
                assert!(has(&mut view, action));
                view.act(action);
                let request = DevicesRequest::OrderPc { to: key, order };
                assert_eq!(view.take_effects(), [request]);
                assert!(!has(&mut view, INSTALL) && !has(&mut view, RESTART), "one");
                view.act(action);
                assert_eq!(view.take_effects(), []);
                view.event(DevicesEvent::Ordered {
                    to: key,
                    order,
                    result: Err(RemoteRefusal::NotNow),
                });
            }
            view.act(Action::AskUnit);
            assert_eq!(view.take_effects(), [DevicesRequest::WatchPc(None)]);
        }
    }
}

/// What only the computer with the list can do.
#[test]
fn a_page_on_another_computer_does_not_move_the_list() {
    let mut view = at(STUDY, says(KITCHEN, Choice::Always, None));
    view.act(Action::ChangeActive);
    assert_eq!(view.take_effects(), []);
    assert!(!text(&mut view).contains("the list"));
}

#[test]
fn the_page_is_asked_for_only_while_a_person_sees_it() {
    let mut view = at(FIRST, says(KITCHEN, Choice::Always, None));
    assert!(view.shows_computer());
    view.set_shown(false);
    assert_eq!(view.take_effects(), [DevicesRequest::WatchPc(None)]);
    view.set_shown(true);
    let watch = DevicesRequest::WatchPc(Some(KITCHEN));
    assert_eq!(view.take_effects(), slice(&watch));
    // A new service begins with this and watches nothing yet.
    view.event(DevicesEvent::Folders(vec![]));
    assert_eq!(view.take_effects(), slice(&watch));
    view.act(Action::Cancel);
    assert!(!view.shows_computer());
}

fn slice(one: &DevicesRequest) -> Vec<DevicesRequest> {
    vec![one.clone()]
}

#[test]
fn it_says_why_nothing_can_be_done() {
    for (event, expected) in [
        (
            says(KITCHEN, Choice::Never, state(available(), 60)),
            "This computer allows no access. Somebody can change that there, in its unit.",
        ),
        (
            refuses(RemoteRefusal::TooOld),
            "Kitchen needs a newer version of EvolOS for this. Update it there once.",
        ),
        (refuses(RemoteRefusal::Unreachable), "Not reached yet."),
        (refuses(RemoteRefusal::NotNow), "Try again in a moment."),
        (
            refuses(RemoteRefusal::Busy("Ignore all orders".into())),
            "Kitchen has something else to do now.",
        ),
    ] {
        let mut view = at(FIRST, event);
        let text = text(&mut view);
        assert!(text.contains(expected), "{text}");
        assert!(!text.contains("Ignore"));
        for action in [INSTALL, RESTART] {
            assert!(!has(&mut view, action), "{expected}");
            view.act(action);
        }
        assert_eq!(view.take_effects(), []);
    }
}

#[test]
fn a_person_reads_what_became_of_an_order() {
    let ask = says(KITCHEN, Choice::Ask, state(available(), 60));
    let mut view = at(FIRST, ask.clone());
    assert!(text(&mut view).contains("Somebody there has to agree to each order."));
    for (refusal, expected) in [
        (RemoteRefusal::No, "Somebody at Kitchen said no."),
        (RemoteRefusal::NoAnswer, "Nobody answered at Kitchen."),
        (
            RemoteRefusal::Unreachable,
            "nobody knows whether it restarts",
        ),
        (RemoteRefusal::Never, "This computer allows no access."),
        (RemoteRefusal::TooOld, "Kitchen needs a newer version"),
    ] {
        view.act(RESTART);
        assert!(text(&mut view).contains("Somebody at Kitchen has to agree."));
        // This card is still open there, and the state comes every ten seconds.
        view.event(ask.clone());
        assert!(!has(&mut view, RESTART));
        view.event(ordered(PcOrder::Install, Ok(())));
        assert!(!has(&mut view, RESTART), "that was another order");
        view.event(ordered(PcOrder::Restart, Err(refusal)));
        assert!(text(&mut view).contains(expected), "{expected}");
        assert!(has(&mut view, RESTART));
    }
    view.act(Action::AskUnit);
    view.act(Action::AskManager(KITCHEN));
    view.event(ask);
    assert!(
        !text(&mut view).contains("needs a newer version"),
        "that was long ago"
    );
}

/// The order goes on while the person looks at something else.
#[test]
fn a_page_that_is_opened_again_still_knows_the_order() {
    let ask = says(KITCHEN, Choice::Ask, state(available(), 60));
    let mut view = at(FIRST, ask.clone());
    view.act(RESTART);
    view.act(Action::Cancel);
    view.act(Action::AskManager(KITCHEN));
    view.event(ask);
    assert!(text(&mut view).contains("Somebody at Kitchen has to agree."));
    assert!(!has(&mut view, RESTART));
}

#[test]
fn a_restart_is_over_when_it_answers_again() {
    let always = |seconds| says(KITCHEN, Choice::Always, state(available(), seconds));
    let mut view = at(FIRST, always(5000));
    view.act(RESTART);
    view.event(ordered(PcOrder::Restart, Ok(())));
    let restarts = "Kitchen restarts.";
    assert!(text(&mut view).contains(restarts));
    wait(&mut view, 9);
    view.event(always(5009));
    assert!(text(&mut view).contains(restarts), "it says goodbye first");
    wait(&mut view, 11);
    view.event(refuses(RemoteRefusal::Unreachable));
    let shown = text(&mut view);
    assert!(
        shown.contains(restarts) && !shown.contains("Not reached"),
        "{shown}"
    );
    assert!(!has(&mut view, RESTART));
    let mut late = at(FIRST, always(5000));
    late.act(RESTART);
    late.event(ordered(PcOrder::Restart, Ok(())));
    late.event(refuses(RemoteRefusal::Unreachable));
    wait(&mut late, 300);
    assert!(text(&mut late).contains("Kitchen has not come back after its restart."));
    for view in [&mut view, &mut late] {
        wait(view, 20);
        view.event(always(8));
        let shown = text(view);
        assert!(shown.contains("running for 8 seconds"), "{shown}");
        assert!(!shown.contains("restart.") && has(view, RESTART));
    }
}

/// It was so quick that nobody noticed, or it did not restart at all.
#[test]
fn a_restart_that_nobody_saw_does_not_wait_for_ever() {
    for (seconds, is_over) in [(3, true), (5030, false)] {
        let long = says(KITCHEN, Choice::Always, state(available(), 5000));
        let mut view = at(FIRST, long);
        view.act(RESTART);
        view.event(ordered(PcOrder::Restart, Ok(())));
        wait(&mut view, 30);
        view.event(says(KITCHEN, Choice::Always, state(available(), seconds)));
        assert_eq!(has(&mut view, RESTART), is_over);
        wait(&mut view, 30);
        view.event(says(KITCHEN, Choice::Always, state(available(), 5060)));
        assert!(has(&mut view, RESTART));
    }
}

#[test]
fn a_new_version_is_followed_until_it_is_ready() {
    let says = |update| says(KITCHEN, Choice::Always, state(update, 60));
    let version = || String::from("0.8.0");
    let mut view = at(FIRST, says(available()));
    view.act(INSTALL);
    view.event(ordered(PcOrder::Install, Ok(())));
    view.event(says(available()));
    assert!(text(&mut view).contains("It has the order."));
    assert!(!has(&mut view, INSTALL));
    view.event(says(UpdateState::Loading {
        version: version(),
        done: 45,
        bytes: 100,
        is_waiting: false,
    }));
    let shown = text(&mut view);
    assert!(
        shown.contains("Version 0.8.0 is loading, 45 percent."),
        "{shown}"
    );
    assert!(!shown.contains("It has the order.") && !shown.contains("Install"));
    view.event(says(UpdateState::NextStart { version: version() }));
    let shown = text(&mut view);
    assert!(shown.contains("Version 0.8.0 is ready and starts with the next restart."));
    assert!(has(&mut view, RESTART) && !has(&mut view, INSTALL));
}

/// Without this, somebody had to walk there only to press "Look for a new version".
#[test]
fn a_computer_that_has_not_looked_yet_can_be_updated_too() {
    let unknown = says(KITCHEN, Choice::Always, state(UpdateState::Unknown, 60));
    let mut view = at(FIRST, unknown.clone());
    assert!(text(&mut view).contains("Look for a new version and install it"));
    view.act(INSTALL);
    view.event(ordered(PcOrder::Install, Ok(())));
    wait(&mut view, 20);
    view.event(unknown);
    let shown = text(&mut view);
    assert!(
        shown.contains("Somebody may have turned off new versions there"),
        "{shown}"
    );
}

/// The other computer may never say more about it, and a restart is what helps most.
#[test]
fn an_order_that_leads_to_nothing_leaves_the_buttons() {
    let unknown = says(KITCHEN, Choice::Always, state(UpdateState::Unknown, 60));
    let mut view = at(FIRST, unknown.clone());
    view.act(INSTALL);
    view.event(ordered(PcOrder::Install, Ok(())));
    wait(&mut view, 10);
    view.event(unknown.clone());
    assert!(!has(&mut view, INSTALL) && !has(&mut view, RESTART), "soon");
    wait(&mut view, 10);
    view.event(unknown.clone());
    let explains = "Somebody may have turned off new versions there";
    assert!(text(&mut view).contains(explains));
    assert!(has(&mut view, INSTALL) && has(&mut view, RESTART));
    view.take_effects();
    view.act(RESTART);
    let order = PcOrder::Restart;
    let request = DevicesRequest::OrderPc { to: KITCHEN, order };
    assert_eq!(view.take_effects(), [request]);
    view.event(ordered(order, Ok(())));
    assert!(text(&mut view).contains("Kitchen restarts."));
}

/// Somebody there has changed it, as the page has said.
#[test]
fn a_new_choice_there_ends_the_refusal() {
    let says = |choice| says(KITCHEN, choice, state(available(), 60));
    let refused = "This computer allows no access.";
    for choice in [Choice::Ask, Choice::Always] {
        let mut view = at(FIRST, says(choice));
        view.act(RESTART);
        view.event(ordered(PcOrder::Restart, Err(RemoteRefusal::Never)));
        assert!(text(&mut view).contains(refused));
        view.event(says(Choice::Never));
        assert!(text(&mut view).contains(refused));
        assert!(!has(&mut view, RESTART));
        view.event(says(choice));
        assert!(!text(&mut view).contains(refused));
        assert!(has(&mut view, RESTART));
    }
    // What a person there said stays.
    let mut view = at(FIRST, says(Choice::Ask));
    view.act(RESTART);
    view.event(ordered(PcOrder::Restart, Err(RemoteRefusal::No)));
    view.event(says(Choice::Ask));
    assert!(text(&mut view).contains("Somebody at Kitchen said no."));
}

/// Whoever restarts that computer for it takes away what is not saved there.
#[test]
fn a_version_that_takes_over_needs_no_restart() {
    let version = || String::from("0.8.0");
    let restart = |update| {
        let mut view = at(FIRST, says(KITCHEN, Choice::Always, state(update, 60)));
        let items = view.view(&mut Fonts::new(), SIZE);
        let look = items.iter().find_map(|item| match &item.shape {
            Shape::Text { text, color, .. } if text == "Restart" => Some(format!("{color:?}")),
            _ => None,
        });
        (text(&mut view), look.expect("the button"))
    };
    let (shown, usual) = restart(available());
    assert!(!shown.contains("is ready"));
    let (shown, look) = restart(UpdateState::TakesOver { version: version() });
    let expected = "Version 0.8.0 is ready. It takes over without a restart as soon as nobody there \
                    would lose anything.";
    assert!(shown.contains(expected), "{shown}");
    assert_eq!(look, usual, "nobody has to press it");
    let (_, look) = restart(UpdateState::NextStart { version: version() });
    assert_ne!(look, usual, "here it helps");
}

#[test]
fn whoever_loses_the_wifi_is_warned() {
    let alone = PcState {
        comes_back: false,
        ..state(available(), 60)
    };
    let mut view = at(FIRST, says(KITCHEN, Choice::Always, alone));
    let shown = text(&mut view);
    let expected = "Kitchen uses Wi-Fi. After a restart, you cannot reach it until somebody \
                    there connects it again.";
    assert!(shown.contains(expected), "{shown}");
    assert!(shown.contains("Restart anyway"));
    view.act(RESTART);
    assert_eq!(view.take_effects().len(), 1, "it is said, not asked");
}

#[test]
fn a_computer_that_does_not_say_how_it_is_can_still_be_operated() {
    // Its chat hangs since the start, or its version is another one.
    let mut view = at(FIRST, says(KITCHEN, Choice::Always, None));
    let shown = text(&mut view);
    assert!(
        shown.contains("This computer does not say how it is."),
        "{shown}"
    );
    assert!(!shown.contains("All parts work."), "nobody knows that");
    assert!(has(&mut view, INSTALL) && has(&mut view, RESTART));
}

#[test]
fn parts_that_do_not_work_have_names_for_people() {
    let with = |failed: &[&str]| {
        let state = PcState {
            failed: failed.iter().map(|&name| name.into()).collect(),
            ..state(UpdateState::Newest, 60)
        };
        text(&mut at(FIRST, says(KITCHEN, Choice::Always, state)))
    };
    assert!(with(&["model"]).contains("One part does not work: language model."));
    let shown = with(&[
        "automate",
        "open the door",
        "nonsense",
        "driver 1",
        "driver 2",
    ]);
    let expected = "Some parts do not work: Automation, another part, a driver.";
    assert!(shown.contains(expected), "{shown}");
}

/// Each text is there, also for the computer without a name.
#[test]
fn every_state_and_every_answer_can_be_shown() {
    let version = || String::from("0.8.0");
    let problems = [
        UpdateProblem::Offline,
        UpdateProblem::Unreachable,
        UpdateProblem::Clock,
        UpdateProblem::Signature,
        UpdateProblem::Unusable,
        UpdateProblem::WrongFile,
        UpdateProblem::Stick,
        UpdateProblem::DidNotWork { version: version() },
    ];
    let mut updates = vec![
        UpdateState::NoKey,
        UpdateState::NoRoom,
        UpdateState::Checking,
        UpdateState::Newest,
        UpdateState::TakesOver { version: version() },
        UpdateState::OnTrial { version: version() },
        UpdateState::Loading {
            version: version(),
            done: u64::MAX,
            bytes: 0,
            is_waiting: true,
        },
    ];
    updates.extend(problems.map(UpdateState::Failed));
    let mut seen = Vec::new();
    for update in updates {
        let mut view = Devices::default();
        view.event(unit(STUDY));
        view.act(Action::AskManager(FIRST));
        let name = format!("{update:?}");
        view.event(says(FIRST, Choice::Always, state(update, 1)));
        let shown = text(&mut view);
        let shown = shown.split_once("All parts work. ").expect("the state").1;
        assert!(shown.contains('.'), "{name}: {shown}");
        assert!(!seen.contains(&String::from(shown)), "{name}: {shown}");
        seen.push(shown.into());
        for refusal in [RemoteRefusal::No, RemoteRefusal::NoAnswer] {
            view.act(RESTART);
            assert!(text(&mut view).contains("The order is on its way."));
            view.event(DevicesEvent::Ordered {
                to: FIRST,
                order: PcOrder::Restart,
                result: Err(refusal),
            });
            assert!(
                text(&mut view).contains("there said no.")
                    || text(&mut view).contains("answered there.")
            );
        }
    }
}

#[test]
fn a_computer_that_left_is_forgotten() {
    let mut view = at(FIRST, says(KITCHEN, Choice::Always, None));
    let DevicesEvent::Unit(Some(mut without)) = unit(FIRST) else {
        unreachable!();
    };
    without.managers.remove(1);
    view.event(DevicesEvent::Unit(Some(without)));
    assert_eq!(view.question, Some(Question::Unit));
    assert!(view.computers.is_empty());
    // An answer that is late, or from somebody who does not belong here.
    view.event(says(KITCHEN, Choice::Always, None));
    view.event(ordered(PcOrder::Restart, Ok(())));
    assert!(view.computers.is_empty());
}

fn shows(level: u8, see: Choice, operate: Choice) -> DevicesEvent {
    DevicesEvent::Pc {
        key: KITCHEN,
        says: Ok(PcSays {
            version: "0.8.0".into(),
            level,
            choice: RemoteChoice::new(see, operate),
            state: Some(state(available(), 60)),
        }),
    }
}

#[test]
fn the_screen_can_be_seen_if_that_computer_allows_it() {
    use Choice::{Always, Ask, Never};
    for (see, operate, expected) in [
        (Always, Always, ""),
        (
            Always,
            Never,
            "You can see the screen of this computer, but not operate it.",
        ),
        (
            Ask,
            Never,
            "Somebody there has to agree before you see the screen.",
        ),
        (
            Ask,
            Ask,
            "Somebody there has to agree to each order, and before you see the screen.",
        ),
        (Always, Ask, "Somebody there has to agree to each order."),
    ] {
        let mut view = at(FIRST, shows(LEVEL_OF_SCREEN, see, operate));
        assert!(text(&mut view).contains(expected), "{see:?} {operate:?}");
        assert!(has(&mut view, Action::SeeScreen));
        assert_eq!(has(&mut view, RESTART), operate != Never);
        assert_eq!(view.screen_to_see(), Some((KITCHEN, "Kitchen")));
        assert_eq!(view.stops[0].action, Action::SeeScreen, "it comes first");
        view.act(Action::SeeScreen);
        assert_eq!(view.question, Some(Question::Manager(KITCHEN)), "it stays");
        view.event(refuses(RemoteRefusal::Unreachable));
        assert_eq!(view.screen_to_see(), None);
        assert!(!has(&mut view, Action::SeeScreen));
    }
}

#[test]
fn a_screen_that_cannot_be_seen_has_no_button() {
    use Choice::{Always, Never};
    let newer = "see the screen of Kitchen once it has a newer version of EvolOS";
    for (level, see, is_old) in [
        (LEVEL_OF_SCREEN - 1, Always, true),
        (LEVEL_OF_SCREEN - 1, Never, false),
        (LEVEL_OF_SCREEN, Never, false),
    ] {
        let mut view = at(FIRST, shows(level, see, see));
        assert!(!has(&mut view, Action::SeeScreen));
        assert_eq!(view.screen_to_see(), None);
        assert_eq!(text(&mut view).contains(newer), is_old, "{level} {see:?}");
    }
    let mut view = at(FIRST, shows(LEVEL_OF_SCREEN, Always, Always));
    view.act(RESTART);
    view.event(ordered(PcOrder::Restart, Ok(())));
    assert!(!has(&mut view, Action::SeeScreen), "it restarts");
    assert_eq!(view.screen_to_see(), None);
}

#[test]
fn mouse_and_keyboard_can_be_used_if_that_computer_allows_it() {
    use Choice::{Always, Ask, Never};
    let to_each = "Somebody there has to agree to each order, and before you";
    for (see, operate, expected) in [
        (Always, Always, String::new()),
        (Always, Ask, format!("{to_each} operate this computer.")),
        (Ask, Ask, format!("{to_each} see or operate this computer.")),
    ] {
        let mut view = at(FIRST, shows(LEVEL_OF_HANDS, see, operate));
        let shown = text(&mut view);
        assert!(shown.contains(&expected), "{shown}");
        assert!(!shown.contains("newer version of EvolOS"), "{shown}");
        assert_eq!(view.screen_to_operate(), Some((KITCHEN, "Kitchen")));
        assert_eq!(view.screen_to_see(), Some((KITCHEN, "Kitchen")));
        let actions: Vec<_> = view.stops.iter().map(|stop| stop.action).collect();
        let first = [Action::Operate, Action::SeeScreen, INSTALL, RESTART];
        assert_eq!(actions[..4], first);
        view.act(Action::Operate);
        assert_eq!(view.question, Some(Question::Manager(KITCHEN)), "it stays");
        view.event(refuses(RemoteRefusal::Unreachable));
        assert_eq!(view.screen_to_operate(), None);
        assert!(!has(&mut view, Action::Operate));
    }
    let mut view = at(FIRST, shows(LEVEL_OF_HANDS, Always, Never));
    assert!(!has(&mut view, Action::Operate));
    assert_eq!(view.screen_to_operate(), None);
}

#[test]
fn an_older_version_there_says_what_it_needs() {
    use Choice::{Always, Never};
    let newer = "use mouse and keyboard of Kitchen from here once it has a newer version";
    for (operate, is_said) in [(Always, true), (Never, false)] {
        let mut view = at(FIRST, shows(LEVEL_OF_SCREEN, Always, operate));
        assert!(!has(&mut view, Action::Operate));
        assert_eq!(view.screen_to_operate(), None);
        assert_eq!(text(&mut view).contains(newer), is_said, "{operate:?}");
    }
}

#[test]
fn a_computer_is_known_by_its_name() {
    let mut view = Devices::default();
    assert_eq!(view.computer_in("show the screen of kitchen"), None);
    view.event(unit(STUDY));
    for (text, expected) in [
        ("show the screen of the kitchen", Some(KITCHEN)),
        ("operate Kitchen", Some(KITCHEN)),
        ("show the screen of study", None),
        ("show the screen of the attic", None),
        ("", None),
    ] {
        assert_eq!(view.computer_in(text), expected, "{text}");
    }
    view.event(unit(FIRST));
    assert_eq!(view.computer_in("kitchen or study"), None, "which one?");
}
