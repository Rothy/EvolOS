use super::super::{PlanWish, is_about_plans, wanted_plan};
use super::*;
use evolos_protocol::{PlanDoes, Side};

const ON: PlanDoes = PlanDoes::TurnsOn;
const OFF: PlanDoes = PlanDoes::TurnsOff;

fn opens(name: &str, opens: bool) -> StartWish {
    let name = name.into();
    StartWish::Opening { name, opens }
}

fn goes(name: &str, on: bool) -> StartWish {
    let name = name.into();
    StartWish::Contact { name, on }
}

fn value(name: &str, side: Side, at: i32) -> StartWish {
    let name = name.into();
    StartWish::Value { name, side, at }
}

#[test]
fn it_reads_what_starts_something() {
    let night = Some((1320, 360));
    for (text, start, between, target, does) in [
        (
            "When the front door opens, turn the hall light on for 5 minutes.",
            opens("front door", true),
            None,
            "hall light",
            PlanDoes::OnFor(300),
        ),
        (
            "Turn on the hall light when the front door is closed",
            opens("front door", false),
            None,
            "hall light",
            ON,
        ),
        (
            "when I open the front door turn off the hall light please",
            opens("front door", true),
            None,
            "hall light",
            OFF,
        ),
        (
            "When the light switch is pressed, turn the hall light on",
            goes("light switch", true),
            None,
            "hall light",
            ON,
        ),
        (
            "When the light switch goes off turn the hall light off",
            goes("light switch", false),
            None,
            "hall light",
            OFF,
        ),
        (
            "Turn the hall light on, if the front door opens between 10 pm and 6 am",
            opens("front door", true),
            night,
            "hall light",
            ON,
        ),
        (
            "Between 22:00 and 6:00, when the front door opens, turn the hall light on",
            opens("front door", true),
            night,
            "hall light",
            ON,
        ),
        (
            "Keep the fan on while the kitchen window is open",
            opens("kitchen window", true),
            None,
            "fan",
            PlanDoes::While,
        ),
        (
            "When the temperature in the bedroom goes above 25 °C, turn the fan on",
            value("temperature in the bedroom", Side::Above, 25_000),
            None,
            "fan",
            ON,
        ),
        (
            "Turn the fan on while the bedroom is above 24.5 degrees",
            value("bedroom", Side::Above, 24_500),
            None,
            "fan",
            PlanDoes::While,
        ),
        (
            "Wenn die Haustür aufgeht, dann schalte bitte das Flurlicht für 5 Minuten an.",
            opens("Haustür", true),
            None,
            "Flurlicht",
            PlanDoes::OnFor(300),
        ),
        (
            "Wenn die Haustür zwischen 22 Uhr und 6 Uhr geöffnet wird, mach das Flurlicht an",
            opens("Haustür", true),
            night,
            "Flurlicht",
            ON,
        ),
        (
            "Mach das Flurlicht aus, sobald ich die Haustür zumache",
            opens("Haustür", false),
            None,
            "Flurlicht",
            OFF,
        ),
        (
            "Wenn das Schlafzimmer über 25 Grad steigt, schalte den Lüfter ein",
            value("Schlafzimmer", Side::Above, 25_000),
            None,
            "Lüfter",
            ON,
        ),
        (
            "Lass den Lüfter an, solange das Fenster offen ist",
            opens("Fenster", true),
            None,
            "Lüfter",
            PlanDoes::While,
        ),
    ] {
        let expected = PlanWish {
            start,
            between,
            target: target.into(),
            does,
        };
        assert_eq!(wanted_plan(text), Some(expected), "{text}");
        assert!(is_about_plans(text), "{text}");
    }
}

#[test]
fn what_is_not_clear_is_for_a_model() {
    for text in [
        "When the front door opens",
        "When, turn the light on",
        "When it opens, turn the light on",
        "When I come home, turn the light on",
        "When the door is not open, turn the light on",
        "When the door opens and it is dark, turn the light on",
        "When the door or the window opens, turn the light on",
        "When the door opens, turn the light on and the fan off",
        "When the door opens, do not turn the light on",
        "When the door opens, turn the light on when it is dark",
        "When the door opens tomorrow, turn the light on",
        "When the door opens at 22:00, turn the light on",
        "When the door opens in the morning, turn the light on",
        "When the door opens after 22:00, turn the light on",
        "When the door opens between 22:00 and 22:00, turn the light on",
        "When the window is open for 10 minutes, turn the fan on",
        "Turn the fan on when the window is open for 10 minutes",
        "While the door is open, turn the light off",
        "While the door is open, turn the light on for 5 minutes",
        "Keep the light on when the door opens",
        "When it gets above 25 degrees, turn the fan on",
        "When the bedroom goes above 80 °F, turn the fan on",
        "When the bedroom goes above, turn the fan on",
        "When the door opens, the window closes, turn the light on",
        "When the door opens, tell me",
        "When the door opens, turn the light on?",
        "Turn the light on at 22:00 between 22:00 and 6:00",
        "Wenn die Tür aufgeht und es dunkel ist, mach das Licht an",
        "Wenn die Tür nicht zu ist, mach das Licht an",
        "Wenn, wenn, wenn",
        "when while",
        "when",
    ] {
        assert_eq!(wanted_plan(text), None, "{text}");
    }
}
