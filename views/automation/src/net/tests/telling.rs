//! What a model hears of the net: in which order, with what was measured, and never more
//! than it can read.

use super::*;

/// All of them stand in the text, in this order.
fn in_this_order(text: &str, lines: &[&str]) {
    let mut rest = text.lines();
    for line in lines {
        assert!(rest.any(|one| one == *line), "{line} in\n{text}");
    }
}

fn worked(ago: u64) -> Option<LastRun> {
    Some(LastRun {
        at: NOW - Duration::from_secs(ago),
        result: Some(Ok(())),
    })
}

/// The lamp is on, and the button has turned it on.
fn lit() -> Automation {
    let mut view = home();
    view.event(AutomationEvent::Thing(output(
        1,
        "lamp",
        "Kitchen",
        Some(true),
    )));
    let pressed = PlanStart::Contact {
        thing: button().id,
        on: true,
    };
    let turns = plan(pressed, lamp().id, PlanDoes::Turns);
    learn_with(&mut view, 2, &turns, PlanState::Ready, worked(180));
    learn_with(&mut view, 1, &evening(), PlanState::Stopped, worked(7200));
    let airs = plan(
        at(7 * 60),
        output(8, "fan", "Kitchen", None).id,
        PlanDoes::TurnsOn,
    );
    view.event(AutomationEvent::Thing(output(
        8,
        "fan",
        "Kitchen",
        Some(false),
    )));
    learn(&mut view, 3, &airs);
    view.view(&mut Fonts::new(), SIZE);
    view
}

#[test]
fn what_is_selected_comes_first_then_its_room_then_the_rest() {
    let mut view = lit();
    node(&mut view, &Key::Output(lamp().id));
    let lines = [
        "The open net is \"All\".",
        "The person has selected: lamp.",
        "The person has selected this automation: When Button goes on, EvolOS turns Lamp on or \
         off. It last worked 3 minutes ago.",
        "Contacts in Hall: button (off).",
        "Outputs in Kitchen: lamp (on).",
        "Outputs in Kitchen: fan (off).",
        "Contacts in Kitchen: window (closed, on is closed).",
        "Automations in the same room:",
        "- Every day at 07:00, EvolOS turns Fan on.",
        "Groups that can switch by themselves: All lights.",
        "Outputs in Cellar that must not switch by themselves: boiler (off).",
        "Outputs in Garden: lights (on).",
        "Values in Office: temperature of Board 6 (21 °C).",
        "Other automations in this net:",
        "- Every day at 22:00, EvolOS turns Lights off. It is stopped. It last worked 2 hours \
         ago.",
    ];
    let text = view.about_net(10_000);
    assert_eq!(text.lines().collect::<Vec<_>>(), lines, "{text}");
    // A chosen room comes first in the same way.
    act(&mut view, Step::Back);
    node(&mut view, &Key::Room("garden".into()));
    in_this_order(
        &view.about_net(10_000),
        &[
            "The person looks at this room: Garden.",
            "Outputs in Garden: lights (on).",
            "Automations in the same room:",
            "Outputs in Kitchen: lamp (on), fan (off).",
            "Other automations in this net:",
        ],
    );
}

#[test]
fn whole_lines_are_cut_from_the_end() {
    let mut view = lit();
    node(&mut view, &Key::Output(lamp().id));
    let whole = view.about_net(10_000);
    for most in 0..whole.len() + 10 {
        let short = view.about_net(most);
        assert!(short.len() <= most, "{} of {most}", short.len());
        assert!(short.is_empty() || short.ends_with('\n'), "whole lines");
        let mut rest = whole.lines();
        for line in short.lines() {
            let is_said_only_now = line == "There are more things in this net.";
            let is_there = is_said_only_now || rest.any(|one| one == line);
            assert!(is_there, "{line} at {most}");
        }
        assert!(!short.ends_with("net:\n") && !short.ends_with("room:\n"));
        if most > 300 {
            assert!(short.contains("It last worked 3 minutes ago."), "{short}");
            assert!(!short.contains("Garden") || short.contains("lamp (on)"));
        }
    }
}

#[test]
fn a_model_hears_how_old_or_wrong_something_is() {
    let mut view = home();
    let old = Some(NOW - Duration::from_secs(600));
    let all = [
        Thing {
            measured: old,
            ..lamp()
        },
        Thing {
            desired: Some(false),
            ..lights()
        },
        Thing {
            is_reached: false,
            ..boiler()
        },
        window(4, "Kitchen", None),
        Thing {
            measured: old,
            ..window(9, "Attic", Some(false))
        },
    ];
    for one in all {
        view.event(AutomationEvent::Thing(one));
    }
    let mut cold = sensor(6, "temperature", 21_000);
    cold.room = Some("Office".into());
    cold.watched = Watched::Silent {
        since: NOW - Duration::from_secs(3 * 3600),
    };
    view.event(AutomationEvent::Sensor(cold));
    let text = view.about_net(10_000);
    for part in [
        "lamp (off, measured 10 minutes ago)",
        "lights (on, should be off)",
        "boiler (not reached)",
        "window (Kitchen) (not measured, on is closed)",
        "window (Attic) (open, measured 10 minutes ago, on is closed)",
        "temperature of Board 6 (21 °C, not reached for 3 hours)",
    ] {
        assert!(text.contains(part), "{part} in\n{text}");
    }
}

#[test]
fn the_page_with_the_things_is_not_the_net() {
    let mut view = home();
    assert!(view.shows_net());
    act(&mut view, Step::Things);
    assert!(!view.shows_net());
    act(&mut view, Step::ToNet);
    assert!(view.shows_net());
    assert!(!Automation::default().shows_net(), "there is no net yet");
}

/// A person can ask in the chat before they have ever opened the view.
#[test]
fn a_model_hears_of_what_nobody_has_drawn() {
    let mut view = empty_home();
    learn(&mut view, 1, &evening());
    let sentence = "- Every day at 22:00, EvolOS turns Lights off.";
    assert!(view.about_net(10_000).contains(sentence));
    view.event(AutomationEvent::PlanGone(1));
    assert!(!view.about_net(10_000).contains(sentence));
    learn(&mut view, 1, &evening());
    assert!(view.propose_to_remove(1));
    assert_eq!(view.selected_plan(), Some(1));
    view.event(AutomationEvent::PlanGone(1));
    assert_eq!(view.selected_plan(), None);
}

#[test]
fn many_names_leave_room_for_the_automations() {
    let mut view = home();
    for number in 0..200_u8 {
        let name = format!("a lamp with a rather long name {number}");
        view.event(AutomationEvent::Thing(output(
            number.wrapping_add(20),
            &name,
            "Hall",
            None,
        )));
    }
    let text = view.about_net(3000);
    assert!(text.contains("There are more things in this net."));
    assert!(
        text.contains("- Every day at 22:00, EvolOS turns Lights off."),
        "{text}"
    );
}
