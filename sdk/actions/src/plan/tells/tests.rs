use evolos_protocol::{EVERY_DAY, PlanDoes, Side};

use super::super::{OneDay, StartWish, is_about_plans, may_be_plan, wanted_plan};

fn opening(name: &str) -> StartWish {
    StartWish::Opening {
        name: name.into(),
        opens: true,
    }
}

fn once(hour: u16, day: OneDay) -> StartWish {
    let minute = hour * 60;
    StartWish::Once { minute, day }
}

#[test]
fn a_person_can_ask_to_be_told() {
    let above = StartWish::Value {
        name: "freezer".into(),
        side: Side::Above,
        at: -10_000,
        unit: "",
    };
    let every_monday = StartWish::At {
        minute: 480,
        days: 1,
    };
    let sunset = StartWish::Sun {
        sets: true,
        after: 0,
        days: EVERY_DAY,
    };
    let tomorrow = OneDay::Ahead(1);
    for (text, start, words) in [
        (
            "Tell me when the front door opens.",
            opening("front door"),
            "",
        ),
        (
            "let me know as soon as the front door opens",
            opening("front door"),
            "",
        ),
        (
            "When the front door opens, tell me",
            opening("front door"),
            "",
        ),
        (
            "When the front door opens tell me",
            opening("front door"),
            "",
        ),
        (
            "When the front door opens, tell me that the post is here",
            opening("front door"),
            "The post is here",
        ),
        ("Tell me if the freezer goes above -10", above, ""),
        (
            "Sag mir Bescheid, wenn das Fenster aufgeht",
            opening("Fenster"),
            "",
        ),
        (
            "Gib mir bitte Bescheid, wenn das Fenster aufgeht",
            opening("Fenster"),
            "",
        ),
        (
            "Wenn das Fenster aufgeht, sag mir Bescheid!",
            opening("Fenster"),
            "",
        ),
        (
            "Sag mir, wenn die Haustür geöffnet wird",
            opening("Haustür"),
            "",
        ),
        (
            "Remind me tomorrow at 7:00 to take the bins out",
            once(7, tomorrow),
            "Take the bins out",
        ),
        (
            "Remind me to take the bins out tomorrow at 7:00",
            once(7, tomorrow),
            "Take the bins out",
        ),
        (
            "Remind me at 7:00 tomorrow to take the bins out",
            once(7, tomorrow),
            "Take the bins out",
        ),
        (
            "Remind me on Monday at 9:00 to call the doctor",
            once(9, OneDay::Next(0)),
            "Call the doctor",
        ),
        (
            "Remind me every Monday at 8:00 of the bins",
            every_monday,
            "Bins",
        ),
        (
            "In 10 minutes, remind me about the pizza",
            StartWish::Soon(10),
            "Pizza",
        ),
        ("Remind me in half an hour", StartWish::Soon(30), ""),
        ("Erinnere mich in 10 Minuten", StartWish::Soon(10), ""),
        (
            "Erinnere mich in 10 Minuten an die Pizza",
            StartWish::Soon(10),
            "Pizza",
        ),
        (
            "Erinner mich in einer Stunde ans Essen",
            StartWish::Soon(60),
            "Essen",
        ),
        (
            "Erinnere mich morgen um 7:00 daran, dass die Müllabfuhr kommt",
            once(7, tomorrow),
            "Die Müllabfuhr kommt",
        ),
        (
            "Sag mir morgen um 7:00 Bescheid, dass die Müllabfuhr kommt",
            once(7, tomorrow),
            "Die Müllabfuhr kommt",
        ),
        (
            "Erinnere mich bei Sonnenuntergang an die Hühner",
            sunset,
            "Hühner",
        ),
    ] {
        let wish = wanted_plan(text).unwrap_or_else(|| panic!("{text}"));
        assert_eq!((wish.start, &wish.target[..]), (start, words), "{text}");
        assert_eq!((wish.does, wish.between), (PlanDoes::Tells, None), "{text}");
        assert!(is_about_plans(text) && may_be_plan(text), "{text}");
    }
    let night = wanted_plan("Tell me when the door opens between 22:00 and 6:00").unwrap();
    assert_eq!(night.between, Some((1320, 360)));
}

/// The sun and a time are also in questions.
#[test]
fn a_question_is_no_wish_to_be_told_later() {
    for text in [
        "Tell me when the sun sets",
        "Sag mir, wann die Sonne untergeht",
        "Tell me what happens at 7:00",
        "Tell me about the front door",
        "Tell me a story",
        "Tell me when the door opens?",
        "Sag mir um 7:00 Bescheid",
        "Tell me while the door is open",
        // Two times, or something that is not understood.
        "Remind me at 7:00 to call mum at 9:00",
        "Remind me tomorrow to call mum",
        "Remind me at 7:00 to call mum when I am at home",
        "Remind me to call mum",
        "Remind me at 7:00 or at 8 to call mum",
    ] {
        assert_eq!(wanted_plan(text), None, "{text}");
    }
    for text in ["Tell me when the sun sets", "Tell me a story"] {
        assert!(!is_about_plans(text), "{text}");
    }
    assert!(is_about_plans("Remind me tomorrow to call mum"));
    assert!(may_be_plan("Tell me when somebody comes home"));
}
