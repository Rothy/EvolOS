use alloc::{string::String, vec::Vec};
use evolos_device::PublicKey;
use evolos_elements::{font::Fonts, paint::Shape};
use evolos_protocol::{
    Choice, Contact, DevicesEvent, DevicesRequest, Joining, Key, ManagerInfo, RemoteChoice,
    UnitInfo, What, keys,
};

use crate::{Action, Devices, state::Question};

const SIZE: (i32, i32) = (1366, 768);
const SMALL: (i32, i32) = (400, 480);

/// This EvolOS started the unit, or joined it as the last one.
fn unit(count: u8, me: u8) -> DevicesEvent {
    let manager = |number| ManagerInfo {
        key: PublicKey([number; 32]),
        name: ["", "Kitchen", "Study"][usize::from(number) - 1].into(),
        is_active: number == 1,
        is_me: number == me,
        contact: Contact::None,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: number == 1,
        can_run_automation: false,
    };
    DevicesEvent::Unit(Some(UnitInfo {
        name: "Home".into(),
        managers: (1..=count).map(manager).collect(),
    }))
}

fn never() -> RemoteChoice {
    RemoteChoice::default()
}

fn remote(choice: RemoteChoice, was_asked: bool, can_save: bool) -> DevicesEvent {
    DevicesEvent::Remote {
        choice,
        was_asked,
        can_save,
    }
}

fn with(events: impl IntoIterator<Item = DevicesEvent>) -> Devices {
    let mut view = Devices::default();
    for event in events {
        view.event(event);
    }
    view
}

/// The digits were the same on both screens.
fn joined(events: impl IntoIterator<Item = DevicesEvent>) -> Devices {
    let mut view = Devices::default();
    view.event(DevicesEvent::UnitFound {
        id: [1; 16],
        name: "Home".into(),
    });
    view.act(Action::FindUnits);
    view.event(DevicesEvent::UnitFound {
        id: [1; 16],
        name: "Home".into(),
    });
    view.act(Action::Join(0));
    view.take_effects();
    for event in events {
        view.event(event);
    }
    view
}

fn allowed(view: &mut Devices) -> Vec<RemoteChoice> {
    let effects = view.take_effects().into_iter();
    let choices = effects.map(|effect| match effect {
        DevicesRequest::AllowRemote(choice) => choice,
        other => panic!("{other:?}"),
    });
    choices.collect()
}

fn texts(view: &mut Devices, size: (i32, i32)) -> String {
    let items = view.view(&mut Fonts::new(), size);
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
fn whoever_joins_is_asked_in_every_order_of_the_events() {
    let events = [
        unit(2, 2),
        remote(never(), false, true),
        DevicesEvent::Joining(Joining::Joined),
    ];
    for order in [[0, 1, 2], [0, 2, 1], [2, 0, 1]] {
        let mut view = joined(order.map(|place: usize| events[place].clone()));
        assert_eq!(view.question, Some(Question::Access), "{order:?}");
        assert!(view.asks_by_itself());
        let text = texts(&mut view, SIZE);
        for part in [
            "What may the other computers of Home do here?",
            "This computer belongs to Home now.",
        ] {
            assert!(text.contains(part), "{text}");
        }
        assert!(!has(&mut view, Action::Save), "nothing is selected");
        view.act(Action::Allowed(What::See, Choice::Ask));
        assert!(!has(&mut view, Action::Save), "one is open");
        view.act(Action::Allowed(What::Operate, Choice::Always));
        view.act(Action::Save);
        let always = RemoteChoice::new(Choice::Always, Choice::Always);
        assert_eq!(allowed(&mut view), [always]);
        assert_eq!(view.question, Some(Question::Unit), "it is in the unit");
        view.event(remote(always, true, true));
        assert!(texts(&mut view, SIZE).contains("Operate this computer Always"));
        view.act(Action::Cancel);
        view.event(unit(2, 2));
        view.event(remote(always, true, true));
        assert_eq!(view.question, None, "once");
    }
}

#[test]
fn the_first_one_is_asked_when_another_one_joins() {
    let mut view = with([unit(1, 1), remote(never(), false, true)]);
    assert_eq!(view.question, None, "nobody else is there");
    view.act(Action::AskAllow);
    view.draft.unit.set("Kitchen");
    view.act(Action::Save);
    view.take_effects();
    view.event(unit(2, 1));
    view.event(remote(never(), false, true));
    assert_eq!(view.question, Some(Question::Meeting), "the digits first");
    view.event(DevicesEvent::Joining(Joining::Joined));
    assert_eq!(view.question, Some(Question::Access));
    assert!(texts(&mut view, SIZE).contains("The other computer belongs to Home now."));
}

#[test]
fn closing_the_question_allows_nothing() {
    for usage in [keys::ESCAPE, keys::ENTER, keys::SPACE] {
        let mut view = with([unit(2, 2), remote(never(), false, true)]);
        assert_eq!(view.question, Some(Question::Access));
        view.act(Action::Allowed(What::Operate, Choice::Always));
        view.view(&mut Fonts::new(), SIZE);
        press(&mut view, usage);
        if usage == keys::ESCAPE {
            assert_eq!(allowed(&mut view), [never()]);
            assert_eq!(view.question, None);
        } else {
            // Somebody was about to press it for something else.
            assert_eq!(allowed(&mut view), []);
            assert_eq!(view.question, Some(Question::Access));
        }
    }
    // Leaving the page in another way is no answer.
    let mut view = with([unit(2, 2), remote(never(), false, true)]);
    view.act(Action::Back);
    assert_eq!(allowed(&mut view), []);
    view.tick(core::time::Duration::from_secs(1));
    assert_eq!(view.question, Some(Question::Access), "it waits");
    view.lost();
    assert_eq!((view.question, allowed(&mut view)), (None, Vec::new()));
}

#[test]
fn a_choice_that_cannot_be_saved_is_asked_only_after_joining() {
    let mut view = with([unit(2, 2), remote(never(), false, false)]);
    view.tick(core::time::Duration::from_secs(1));
    assert_eq!(view.question, None, "it would come with each start");
    let events = [
        unit(2, 2),
        remote(never(), false, false),
        DevicesEvent::Joining(Joining::Joined),
    ];
    let mut view = joined(events);
    assert_eq!(view.question, Some(Question::Access));
    assert!(texts(&mut view, SIZE).contains("Your choice counts until the next start."));
}

#[test]
fn it_waits_until_no_other_dialog_is_open() {
    let mut view = with([unit(2, 2)]);
    view.act(Action::AskUnit);
    view.event(remote(never(), false, true));
    assert_eq!(view.question, Some(Question::Unit), "a person opened it");
    view.act(Action::Cancel);
    view.tick(core::time::Duration::from_secs(1));
    assert_eq!(view.question, Some(Question::Access));
}

#[test]
fn a_person_changes_it_in_the_unit() {
    let ask = RemoteChoice::new(Choice::Always, Choice::Ask);
    let mut view = with([unit(2, 1), remote(ask, true, true)]);
    assert_eq!(view.question, None);
    view.act(Action::AskUnit);
    let text = texts(&mut view, SIZE);
    assert!(text.contains("Operate this computer Ask here"), "{text}");
    assert!(text.contains("See this screen Always"), "{text}");
    view.act(Action::AskAccess);
    assert!(!view.asks_by_itself());
    let text = texts(&mut view, SIZE);
    assert!(
        text.contains("They see everything that you see here"),
        "{text}"
    );
    let hands = "They use mouse and keyboard here and can do all that you can do";
    assert!(text.contains(hands), "{text}");
    assert!(has(&mut view, Action::Save), "the old choice is selected");
    view.act(Action::Allowed(What::Operate, Choice::Never));
    press(&mut view, keys::ESCAPE);
    assert_eq!(allowed(&mut view), [], "the old choice stays");
    assert_eq!(view.question, Some(Question::Unit));
    view.act(Action::AskAccess);
    view.act(Action::Allowed(What::See, Choice::Never));
    view.act(Action::Save);
    assert_eq!(
        allowed(&mut view),
        [never()],
        "nobody operates without seeing"
    );
}

#[test]
fn one_choice_moves_the_other_one() {
    let mut view = with([unit(2, 2), remote(never(), false, true)]);
    for (what, choice, see, operate) in [
        (What::Operate, Choice::Ask, Choice::Ask, Choice::Ask),
        (What::See, Choice::Always, Choice::Always, Choice::Ask),
        (What::Operate, Choice::Never, Choice::Always, Choice::Never),
        (
            What::Operate,
            Choice::Always,
            Choice::Always,
            Choice::Always,
        ),
        (What::See, Choice::Ask, Choice::Ask, Choice::Ask),
    ] {
        view.act(Action::Allowed(what, choice));
        view.act(Action::Save);
        assert_eq!(allowed(&mut view), [RemoteChoice::new(see, operate)]);
        view.act(Action::AskAccess);
    }
}

#[test]
fn without_a_unit_there_is_no_question() {
    let mut view = with([DevicesEvent::Unit(None), remote(never(), false, true)]);
    view.act(Action::AskAccess);
    assert_eq!(view.question, None);
    let mut view = with([unit(2, 2), remote(never(), false, true)]);
    view.event(DevicesEvent::Unit(None));
    assert_eq!((view.question, allowed(&mut view)), (None, Vec::new()));
    // The service has not read the stick yet.
    let mut view = with([unit(2, 2)]);
    view.act(Action::AskUnit);
    assert!(!has(&mut view, Action::AskAccess));
}

#[test]
fn the_whole_question_can_be_used_on_a_small_screen() {
    for size in [SIZE, SMALL, (320, 200)] {
        let mut view = with([unit(2, 2), remote(never(), false, true)]);
        view.view(&mut Fonts::new(), size);
        let mut seen = Vec::new();
        for _ in 0..12 {
            view.move_focus(true);
            view.view(&mut Fonts::new(), size);
            seen.extend(view.focus);
        }
        for what in [What::See, What::Operate] {
            for choice in [Choice::Never, Choice::Ask, Choice::Always] {
                assert!(seen.contains(&Action::Allowed(what, choice)), "{size:?}");
            }
        }
        assert!(seen.contains(&Action::Cancel));
    }
}

/// Somebody stopped a session, and a click makes it less from now on.
#[test]
fn a_click_allows_less_but_never_more() {
    use Choice::{Always, Ask, Never};
    let mut view = with([unit(2, 1)]);
    assert_eq!(view.allows(What::See), None);
    view.allow_at_most(Ask);
    assert_eq!(allowed(&mut view), [], "nothing is known yet");
    for (known, most, expected) in [
        ((Always, Always), Ask, (Ask, Ask)),
        ((Always, Always), Never, (Never, Never)),
        ((Always, Never), Ask, (Ask, Never)),
        ((Ask, Never), Always, (Ask, Never)),
    ] {
        let mut view = with([
            unit(2, 1),
            remote(RemoteChoice::new(known.0, known.1), true, true),
        ]);
        view.take_effects();
        view.allow_at_most(most);
        let expected = RemoteChoice::new(expected.0, expected.1);
        assert_eq!(allowed(&mut view), [expected]);
        assert_eq!(view.allows(What::See), Some(expected.of(What::See)));
    }
}

#[test]
fn only_more_than_before_needs_somebody_here() {
    use Choice::{Always, Ask, Never};
    let ask = RemoteChoice::new(Ask, Ask);
    for (see, operate, is_more) in [
        (Never, Never, false),
        (Ask, Never, false),
        (Ask, Ask, false),
        (Always, Ask, true),
        (Always, Never, true),
        (Always, Always, true),
    ] {
        let mut view = with([unit(2, 1), remote(ask, true, true)]);
        assert!(!view.allows_more());
        view.act(Action::AskUnit);
        view.act(Action::AskAccess);
        assert!(!view.allows_more(), "what was there before");
        view.act(Action::Allowed(What::See, see));
        view.act(Action::Allowed(What::Operate, operate));
        assert_eq!(view.allows_more(), is_more, "{see:?} {operate:?}");
    }
}

#[test]
fn the_question_says_who_has_to_answer_until_it_is_another_one() {
    let sentence = "Only somebody who sits at this computer can agree to this.";
    let mut view = with([unit(2, 1), remote(never(), true, true)]);
    view.act(Action::AskUnit);
    view.act(Action::AskAccess);
    assert!(!texts(&mut view, SIZE).contains(sentence));
    view.says_only_here();
    assert!(texts(&mut view, SIZE).contains(sentence));
    view.act(Action::Cancel);
    view.act(Action::AskAccess);
    assert!(!texts(&mut view, SIZE).contains(sentence));

    let mut view = joined([DevicesEvent::Joining(Joining::Digits(123_456))]);
    view.says_only_here();
    assert!(texts(&mut view, SIZE).contains(sentence));
    view.event(DevicesEvent::Joining(Joining::Digits(123_457)));
    assert!(!texts(&mut view, SIZE).contains(sentence));
}
