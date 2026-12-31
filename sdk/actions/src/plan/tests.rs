use super::*;
use crate::{ACTIONS, Answer, Call, Consent, may_be_call, read as read_answer};
use evolos_protocol::{WEEKEND, WORKDAYS};
use std::format;

fn call(name: &str, arguments: &str) -> String {
    format!(r#"{{"name": "{name}", "arguments": {arguments}}}"#)
}

fn wish(arguments: &str) -> Result<PlanWish, NoWish> {
    plan_wish(&call(MAKE_AUTOMATION, arguments)).unwrap()
}

fn at(minute: u16, days: u8, target: &str, does: PlanDoes) -> PlanWish {
    PlanWish {
        start: StartWish::At { minute, days },
        between: None,
        target: target.into(),
        does,
    }
}

#[test]
fn a_model_makes_an_automation() {
    let light = |start, between, does| PlanWish {
        start,
        between,
        target: "Hall light".into(),
        does,
    };
    let door = |on| StartWish::Contact {
        name: "Door".into(),
        on,
    };
    for (arguments, expected) in [
        (
            r#"{"when": "22:00", "what": "Hall light", "does": "off"}"#,
            at(1320, EVERY_DAY, "Hall light", PlanDoes::TurnsOff),
        ),
        (
            r#"{"when": "7 pm", "is": "", "days": "Mon-Fri", "only_from": null, "what": "Hall light", "does": "On"}"#,
            at(1140, WORKDAYS, "Hall light", PlanDoes::TurnsOn),
        ),
        (
            r#"{"when": "6:30", "days": ["Sat", "Sun"], "what": "Pump", "does": "on_for", "minutes": 10}"#,
            at(390, WEEKEND, "Pump", PlanDoes::OnFor(600)),
        ),
        (
            r#"{"when": "6:30", "what": "Pump", "does": "on", "minutes": "10 minutes"}"#,
            at(390, EVERY_DAY, "Pump", PlanDoes::OnFor(600)),
        ),
        (
            r#"{"when": "Door", "is": "on", "only_from": "22:00", "only_to": "6 Uhr", "what": "Hall light", "does": "while"}"#,
            light(door(true), Some((1320, 360)), PlanDoes::While),
        ),
        (
            r#"{"when": "Door", "is": false, "only_from": "18:00", "only_to": "24:00", "days": "every day", "what": "Hall light", "does": "change", "minutes": 0}"#,
            light(door(false), Some((1080, 0)), PlanDoes::Turns),
        ),
        (
            r#"{"when": "Greenhouse", "is": "below 21.5 °C", "what": "Hall light", "does": "turn_on"}"#,
            light(
                StartWish::Value {
                    name: "Greenhouse".into(),
                    side: Side::Below,
                    at: 21_500,
                    unit: "°C",
                },
                None,
                PlanDoes::TurnsOn,
            ),
        ),
    ] {
        assert_eq!(wish(arguments), Ok(expected), "{arguments}");
    }
}

#[test]
fn a_model_makes_a_reminder() {
    let words = |arguments| wish(arguments).map(|wish| (wish.target, wish.does));
    for (arguments, expected) in [
        (
            r#"{"when": "7:00", "days": "tomorrow", "what": "\"Take the bins out\"", "does": "tell"}"#,
            "Take the bins out",
        ),
        (r#"{"when": "Door", "is": "open", "does": "tell_me"}"#, ""),
        (
            r#"{"when": "in 10 minutes", "what": "", "does": "remind", "minutes": 10}"#,
            "",
        ),
    ] {
        assert_eq!(words(arguments), Ok((expected.into(), PlanDoes::Tells)));
    }
    let long = "x".repeat(81);
    let long = format!(r#"{{"when": "7:00", "what": "{long}", "does": "tell"}}"#);
    assert_eq!(wish(&long), Err(NoWish::Words));
}

#[test]
fn what_is_wrong_is_named_and_never_invented() {
    for (arguments, expected) in [
        ("{}", NoWish::Start),
        (r#"{"what": "Pump", "does": "on"}"#, NoWish::Start),
        (
            r#"{"when": "7", "what": "Pump", "does": "on"}"#,
            NoWish::Start,
        ),
        (
            r#"{"when": "25:00", "what": "Pump", "does": "on"}"#,
            NoWish::Start,
        ),
        (
            r#"{"when": {"at": "7:00"}, "what": "Pump", "does": "on"}"#,
            NoWish::Start,
        ),
        (
            r#"{"when": "dusk", "what": "Pump", "does": "on"}"#,
            NoWish::Sun,
        ),
        (
            r#"{"when": "4 hours before sunset", "what": "Pump", "does": "on"}"#,
            NoWish::Sun,
        ),
        (
            r#"{"when": "until sunset", "what": "Pump", "does": "on"}"#,
            NoWish::Sun,
        ),
        (
            r#"{"when": "sunset", "days": "sometimes", "what": "Pump", "does": "on"}"#,
            NoWish::Days,
        ),
        (
            r#"{"when": "sunset", "is": "on", "what": "Pump", "does": "on"}"#,
            NoWish::OnlyWithoutTime,
        ),
        (
            r#"{"when": "sunset", "only_from": "8:00", "only_to": "22:00", "what": "Pump", "does": "on"}"#,
            NoWish::OnlyWithoutTime,
        ),
        (
            r#"{"when": "sunset", "what": "Pump", "does": "while"}"#,
            NoWish::WhileATime,
        ),
        (
            r#"{"when": "Door", "what": "Pump", "does": "on"}"#,
            NoWish::State,
        ),
        (
            r#"{"when": "Door", "is": "loud", "what": "Pump", "does": "on"}"#,
            NoWish::State,
        ),
        (
            r#"{"when": "Heat", "is": "above", "what": "Pump", "does": "on"}"#,
            NoWish::State,
        ),
        (
            r#"{"when": "Heat", "is": "above 70 °F", "what": "Pump", "does": "on"}"#,
            NoWish::State,
        ),
        (
            r#"{"when": "7:00", "days": "sometimes", "what": "Pump", "does": "on"}"#,
            NoWish::Days,
        ),
        (
            r#"{"when": "7:00", "days": [1, 2], "what": "Pump", "does": "on"}"#,
            NoWish::Days,
        ),
        (
            r#"{"when": "Door", "is": "on", "days": "Monday", "what": "Pump", "does": "on"}"#,
            NoWish::DaysWithoutTime,
        ),
        (
            r#"{"when": "7:00", "is": "on", "what": "Pump", "does": "on"}"#,
            NoWish::OnlyWithoutTime,
        ),
        (
            r#"{"when": "7:00", "only_to": "8:00", "what": "Pump", "does": "on"}"#,
            NoWish::OnlyWithoutTime,
        ),
        (
            r#"{"when": "Door", "is": "on", "only_from": "8:00", "what": "Pump", "does": "on"}"#,
            NoWish::Between,
        ),
        (
            r#"{"when": "Door", "is": "on", "only_from": "8:00", "only_to": "8 am", "what": "Pump", "does": "on"}"#,
            NoWish::Between,
        ),
        (r#"{"when": "7:00", "does": "on"}"#, NoWish::Target),
        (
            r#"{"when": "7:00", "what": " ", "does": "on"}"#,
            NoWish::Target,
        ),
        (
            r#"{"when": "7:00", "what": "Pump\nLight", "does": "on"}"#,
            NoWish::Target,
        ),
        (r#"{"when": "7:00", "what": "Pump"}"#, NoWish::Does),
        (
            r#"{"when": "7:00", "what": "Pump", "does": "dim"}"#,
            NoWish::Does,
        ),
        (
            r#"{"when": "7:00", "what": "Pump", "does": "on_for"}"#,
            NoWish::Long,
        ),
        (
            r#"{"when": "7:00", "what": "Pump", "does": "on_for", "minutes": 0}"#,
            NoWish::Long,
        ),
        (
            r#"{"when": "7:00", "what": "Pump", "does": "on_for", "minutes": 1441}"#,
            NoWish::Long,
        ),
        (
            r#"{"when": "7:00", "what": "Pump", "does": "on_for", "minutes": -5}"#,
            NoWish::Long,
        ),
        (
            r#"{"when": "7:00", "what": "Pump", "does": "off", "minutes": 5}"#,
            NoWish::OnlyOnForAWhile,
        ),
        (
            r#"{"when": "7:00", "what": "Pump", "does": "while"}"#,
            NoWish::WhileATime,
        ),
    ] {
        assert_eq!(wish(arguments), Err(expected), "{arguments}");
    }
    let long = format!(
        r#"{{"when": "7:00", "what": "{}", "does": "on"}}"#,
        "x".repeat(LONGEST_NAME + 1)
    );
    assert_eq!(wish(&long), Err(NoWish::Target));
}

#[test]
fn a_call_is_one_also_if_something_is_missing() {
    for (name, expected) in [
        (MAKE_AUTOMATION, Call::MakeAutomation),
        (CHANGE_AUTOMATION, Call::ChangeAutomation),
        (REMOVE_AUTOMATION, Call::RemoveAutomation),
    ] {
        let answer = call(name, "{}");
        assert_eq!(read_answer(&answer), Answer::Call(expected));
        assert_eq!(plan_wish(&answer).is_some(), name != REMOVE_AUTOMATION);
        assert!(may_be_call(&answer[..20]));
        assert_eq!(expected.name(), name);
        // The person agrees in the view, where they see what it is.
        assert_eq!(expected.consent(), Consent::Never);
        assert!(ACTIONS.iter().all(|other| other.name != name));
    }
    // Nobody may lose a part of what they wanted without a word.
    let more = r#"{"when": "7:00", "what": "Pump", "does": "on", "only_if": "dark"}"#;
    assert_eq!(read_answer(&call(MAKE_AUTOMATION, more)), Answer::Unusable);
    let good = call(
        MAKE_AUTOMATION,
        r#"{"when": "7:00", "what": "Pump", "does": "on"}"#,
    );
    let inside = format!("You could write this: {good}");
    assert_eq!(read_answer(&inside), Answer::Words);
    assert_eq!(plan_wish(&inside), None);
    assert_eq!(plan_wish(&call("restart", "{}")), None);
    assert_eq!(plan_wish("At 7:00, the pump goes on."), None);
}

#[test]
fn a_model_learns_how_to_call_them() {
    let text = about_automation();
    for action in &AUTOMATION_ACTIONS {
        assert!(text.contains(action.name));
        let schema: Value = serde_json::from_str(&action.describe()).unwrap();
        let schema = &schema["function"]["parameters"];
        let properties = schema["properties"].as_object().unwrap();
        assert_eq!(properties.len(), action.parameters.len());
        assert!(properties.values().all(|one| one["type"] == "string"));
    }
    // The small model has to read it with the question.
    assert!(text.len() < 2300, "{} bytes", text.len());
}

#[test]
fn times_are_read_as_people_write_them() {
    for (text, expected) in [
        ("22:00", 1320),
        ("7:00", 420),
        ("07:05:00", 425),
        ("22.30", 1350),
        ("7 pm", 1140),
        ("7PM", 1140),
        ("7:30 p.m.", 1170),
        ("12 am", 0),
        ("12 pm", 720),
        ("00:30 AM", 30),
        ("22:00 PM", 1320),
        ("at 6:15", 375),
        ("um 22 Uhr", 1320),
        ("7 Uhr 30", 450),
        ("7:30 Uhr", 450),
        ("22", 1320),
        ("noon", 720),
        ("Mitternacht", 0),
    ] {
        assert_eq!(minute(text), Some(expected), "{text}");
    }
    for text in [
        "",
        "7",
        "12",
        "24:00",
        "7:60",
        "7:5",
        "13 am",
        "0 pm",
        "7:00:30",
        "7:00:00:00",
        "-7:00",
        "+7:00",
        "7::00",
        "half past seven",
        "7 pm or 8 pm",
        "Uhr",
        "2200",
        "7 Uhr abends",
    ] {
        assert_eq!(minute(text), None, "{text}");
    }
    assert_eq!(minute_of_end("24:00"), Some(0));
}

#[test]
fn days_are_read_as_people_write_them() {
    const MONDAY: u8 = 1;
    const SUNDAY: u8 = 1 << 6;
    for (text, expected) in [
        ("every day", EVERY_DAY),
        ("Täglich", EVERY_DAY),
        ("jeden Tag", EVERY_DAY),
        ("Mon-Fri", WORKDAYS),
        ("Mo–Fr", WORKDAYS),
        ("Monday to Friday", WORKDAYS),
        ("von Montag bis Freitag", WORKDAYS),
        ("workdays", WORKDAYS),
        ("on weekdays", WORKDAYS),
        ("am Wochenende", WEEKEND),
        ("Sat, Sun", WEEKEND),
        ("Sun-Mon", SUNDAY | MONDAY),
        ("Sat - Mon", WEEKEND | MONDAY),
        ("every Monday and Sunday", MONDAY | SUNDAY),
        ("montags", MONDAY),
        ("Mon.", MONDAY),
        ("every day from Monday to Friday", WORKDAYS),
        ("every day, Monday to Friday", WORKDAYS),
        ("täglich von Montag bis Freitag", WORKDAYS),
        ("jeden Tag Mo-Fr", WORKDAYS),
        ("daily on weekdays", WORKDAYS),
        ("workdays, Monday to Friday", WORKDAYS),
        ("every weekend day", WEEKEND),
        ("weekend days", WEEKEND),
        ("every day, Monday and Sunday", MONDAY | SUNDAY),
        ("workdays & weekends", EVERY_DAY),
        ("weekends and Monday", WEEKEND | MONDAY),
    ] {
        assert_eq!(days(text), Some(expected), "{text}");
    }
    for text in [
        "",
        "never",
        "once",
        "tomorrow",
        "every other day",
        "not Monday",
        "all but Sunday",
        "Mon-",
        "1-5",
        "and",
        "every",
        "every day and Sunday",
        "Sunday and every day",
        "workdays, Monday",
        "every first Monday",
    ] {
        assert_eq!(days(text), None, "{text}");
    }
}

#[test]
fn limits_and_times_are_read_exactly() {
    for (text, expected) in [
        ("above 25", (Side::Above, 25_000)),
        ("Over 21,5 °C", (Side::Above, 21_500)),
        ("> 50 lx", (Side::Above, 50_000)),
        ("below -3.25", (Side::Below, -3_250)),
        ("unter −3", (Side::Below, -3_000)),
        ("less than 20 %", (Side::Below, 20_000)),
        ("above 0.125", (Side::Above, 125)),
        ("above 0,125", (Side::Above, 125)),
        ("above 21.55", (Side::Above, 21_550)),
    ] {
        let found = limit(text).map(|(side, at, _)| (side, at));
        assert_eq!(found, Some(expected), "{text}");
    }
    for (text, unit) in [
        ("above 25", ""),
        ("above 25 degrees celsius", "°C"),
        ("wärmer als 25", "°C"),
        ("over 60 percent", "%"),
        ("unter 5 Watt", "W"),
        ("> 50 lux", "lx"),
    ] {
        assert_eq!(limit(text).map(|(_, _, unit)| unit), Some(unit), "{text}");
    }
    for text in [
        "",
        "25",
        "above",
        "above x",
        "above 1,000",
        "above 1.000 lx",
        "above 1.500",
        "below -1.000",
        "above 1.2345",
        "above 25 kW",
        "above 25 °F",
        "warmer than 25 %",
        "above 25 or below 10",
        "about 25",
        "above 9999999999",
        "above --3",
        "above 1.2.3",
        "above .5",
        "aboveground 5",
    ] {
        assert_eq!(limit(text), None, "{text}");
    }
    for (text, expected) in [
        ("10", 600),
        ("0.5", 30),
        ("10 minutes", 600),
        ("10min", 600),
        ("90 s", 90),
        ("1.5 hours", 5400),
        ("1,5 Stunden", 5400),
        ("an hour", 3600),
        ("1 h 30 min", 5400),
        ("1 hour and 30 minutes", 5400),
        ("24 h", 86_400),
    ] {
        assert_eq!(seconds(text), Some(expected), "{text}");
    }
    for text in [
        "",
        "0",
        "-5",
        "minutes",
        "10 days",
        "25 h",
        "24 h 1 s",
        "10 20",
        "and 5 min",
        "0.0001 h",
        "10 minutes later",
        "99999999 h",
    ] {
        assert_eq!(seconds(text), None, "{text}");
    }
}

#[test]
fn plain_sentences_need_no_model() {
    const TUESDAY: u8 = 1 << 1;
    let (on, off) = (PlanDoes::TurnsOn, PlanDoes::TurnsOff);
    for (text, minute, days, target, does) in [
        (
            "Turn the garden lights on at 22:00",
            1320,
            EVERY_DAY,
            "garden lights",
            on,
        ),
        (
            "at 10 pm turn the Hall Light off",
            1320,
            EVERY_DAY,
            "Hall Light",
            off,
        ),
        (
            "Please switch off light-2 at 7:30 am.",
            450,
            EVERY_DAY,
            "light-2",
            off,
        ),
        (
            "Turn the light at the door on at 22:00",
            1320,
            EVERY_DAY,
            "light at the door",
            on,
        ),
        (
            "Turn the pump on for 10 minutes every day at 6:30",
            390,
            EVERY_DAY,
            "pump",
            PlanDoes::OnFor(600),
        ),
        (
            "At 6:30, turn on the pump for 1 hour and 30 minutes",
            390,
            EVERY_DAY,
            "pump",
            PlanDoes::OnFor(5400),
        ),
        (
            "Turn the pump off on weekdays at 6:30",
            390,
            WORKDAYS,
            "pump",
            off,
        ),
        (
            "Turn on the pump on weekends at 6:30!",
            390,
            WEEKEND,
            "pump",
            on,
        ),
        (
            "Turn the pump on every Tuesday at noon",
            720,
            TUESDAY,
            "pump",
            on,
        ),
        (
            "Turn the pump on from Monday to Friday at 6:30",
            390,
            WORKDAYS,
            "pump",
            on,
        ),
        (
            "Turn the pump on every day from Monday to Friday at 6:30",
            390,
            WORKDAYS,
            "pump",
            on,
        ),
        (
            "Schalte die Pumpe täglich von Montag bis Freitag um 6:30 ein",
            390,
            WORKDAYS,
            "Pumpe",
            on,
        ),
        (
            "Turn the pump on every weekend day at 6:30",
            390,
            WEEKEND,
            "pump",
            on,
        ),
        (
            "Schalte das Hoflicht um 22 Uhr aus",
            1320,
            EVERY_DAY,
            "Hoflicht",
            off,
        ),
        (
            "Schalte um 22 Uhr das Hoflicht aus",
            1320,
            EVERY_DAY,
            "Hoflicht",
            off,
        ),
        (
            "Um 22:30 Uhr mach bitte das Licht im Flur aus",
            1350,
            EVERY_DAY,
            "Licht im Flur",
            off,
        ),
        (
            "Schalte die Pumpe täglich um 6:30 Uhr für 10 Minuten ein",
            390,
            EVERY_DAY,
            "Pumpe",
            PlanDoes::OnFor(600),
        ),
        (
            "Schalte die Pumpe jeden Dienstag um 7 Uhr an",
            420,
            TUESDAY,
            "Pumpe",
            on,
        ),
    ] {
        assert_eq!(
            wanted_plan(text),
            Some(at(minute, days, target, does)),
            "{text}"
        );
        assert!(is_about_plans(text), "{text}");
    }
}

#[test]
fn a_single_time_needs_no_model() {
    use OneDay::{Ahead, Next};
    let (on, off) = (PlanDoes::TurnsOn, PlanDoes::TurnsOff);
    let once = |minute, day| StartWish::Once { minute, day };
    for (text, start, target, does) in [
        (
            "Turn the lamp off in 10 minutes",
            StartWish::Soon(10),
            "lamp",
            off,
        ),
        (
            "In 10min turn the lamp off",
            StartWish::Soon(10),
            "lamp",
            off,
        ),
        (
            "In half an hour, turn the lamp on",
            StartWish::Soon(30),
            "lamp",
            on,
        ),
        (
            "Turn off the lamp in an hour",
            StartWish::Soon(60),
            "lamp",
            off,
        ),
        (
            "Turn off the lamp in an hour and a half",
            StartWish::Soon(90),
            "lamp",
            off,
        ),
        (
            "Turn off the lamp in two hours",
            StartWish::Soon(120),
            "lamp",
            off,
        ),
        (
            "Turn the light in the hall on in 5 minutes for 10 minutes",
            StartWish::Soon(5),
            "light in the hall",
            PlanDoes::OnFor(600),
        ),
        (
            "Schalte die Lampe in 10 Minuten aus",
            StartWish::Soon(10),
            "Lampe",
            off,
        ),
        (
            "Mach in einer halben Stunde die Lampe an",
            StartWish::Soon(30),
            "Lampe",
            on,
        ),
        (
            "Schalte die Lampe in einer Stunde aus",
            StartWish::Soon(60),
            "Lampe",
            off,
        ),
        (
            "Schalte die Lampe in zwei Stunden aus",
            StartWish::Soon(120),
            "Lampe",
            off,
        ),
        (
            "Schalte die Lampe in einer Viertelstunde aus",
            StartWish::Soon(15),
            "Lampe",
            off,
        ),
        (
            "Turn the lamp on at 22:00 today",
            once(1320, Ahead(0)),
            "lamp",
            on,
        ),
        (
            "Turn the lamp on at 22:00 tomorrow",
            once(1320, Ahead(1)),
            "lamp",
            on,
        ),
        (
            "Tomorrow turn the lamp on at 22:00",
            once(1320, Ahead(1)),
            "lamp",
            on,
        ),
        (
            "Tomorrow at 7:00, turn the lamp on",
            once(420, Ahead(1)),
            "lamp",
            on,
        ),
        (
            "Turn the lamp off tomorrow morning at 7",
            once(420, Ahead(1)),
            "lamp",
            off,
        ),
        (
            "Turn the lamp off tonight at 8",
            once(1200, Ahead(0)),
            "lamp",
            off,
        ),
        (
            "Turn the lamp off tonight at 8:30",
            once(1230, Ahead(0)),
            "lamp",
            off,
        ),
        (
            "Turn the lamp off tonight at 10 pm",
            once(1320, Ahead(0)),
            "lamp",
            off,
        ),
        (
            "Turn the lamp off this afternoon at 3",
            once(900, Ahead(0)),
            "lamp",
            off,
        ),
        (
            "Turn the lamp off the day after tomorrow at 7:00",
            once(420, Ahead(2)),
            "lamp",
            off,
        ),
        (
            "Turn the lamp off on Monday at 22:00",
            once(1320, Next(0)),
            "lamp",
            off,
        ),
        (
            "Turn the lamp on on Sunday at 22:00",
            once(1320, Next(6)),
            "lamp",
            on,
        ),
        (
            "On Friday evening at 9, turn the lamp off",
            once(1260, Next(4)),
            "lamp",
            off,
        ),
        (
            "Schalte die Lampe morgen um 7 Uhr an",
            once(420, Ahead(1)),
            "Lampe",
            on,
        ),
        (
            "Schalte die Lampe morgen früh um 7 an",
            once(420, Ahead(1)),
            "Lampe",
            on,
        ),
        (
            "Schalte die Lampe heute Abend um 8 aus",
            once(1200, Ahead(0)),
            "Lampe",
            off,
        ),
        (
            "Schalte die Lampe übermorgen um 7 Uhr aus",
            once(420, Ahead(2)),
            "Lampe",
            off,
        ),
        (
            "Schalte die Lampe am Montag um 22 Uhr aus",
            once(1320, Next(0)),
            "Lampe",
            off,
        ),
        (
            "Mach am Freitag um 22 Uhr die Lampe an",
            once(1320, Next(4)),
            "Lampe",
            on,
        ),
    ] {
        let expected = PlanWish {
            start,
            between: None,
            target: target.into(),
            does,
        };
        assert_eq!(wanted_plan(text), Some(expected), "{text}");
        assert!(is_about_plans(text) && may_be_later(text), "{text}");
    }
}

#[test]
fn a_model_can_say_a_single_time() {
    let start = |when: &str, days: &str| {
        let arguments =
            format!(r#"{{"when": "{when}", "days": "{days}", "what": "Pump", "does": "on"}}"#);
        wish(&arguments).map(|wish| wish.start)
    };
    let once = |minute, ahead| {
        let day = OneDay::Ahead(ahead);
        Ok(StartWish::Once { minute, day })
    };
    assert_eq!(start("in 10 minutes", ""), Ok(StartWish::Soon(10)));
    assert_eq!(start("22:00", "today"), once(1320, 0));
    assert_eq!(start("7:00", "tomorrow"), once(420, 1));
    assert_eq!(start("7:00", "morgen"), once(420, 1));
    let monday = StartWish::At {
        minute: 420,
        days: 1,
    };
    assert_eq!(start("7:00", "Monday"), Ok(monday));
    let both = r#"{"when": "in 10 minutes", "is": "on", "what": "Pump", "does": "on"}"#;
    assert_eq!(wish(both), Err(NoWish::OnlyWithoutTime));
    let lasts = r#"{"when": "in 10 minutes", "what": "Pump", "does": "while"}"#;
    assert_eq!(wish(lasts), Err(NoWish::WhileATime));
}

fn by_sun(sets: bool, after: i16, days: u8) -> StartWish {
    StartWish::Sun { sets, after, days }
}

fn sun_once(sets: bool, after: i16, day: OneDay) -> StartWish {
    StartWish::SunOnce { sets, after, day }
}

#[test]
fn sunrise_and_sunset_are_read_as_people_say_them() {
    let today = OneDay::Ahead(0);
    let tomorrow = OneDay::Ahead(1);
    for (text, start) in [
        ("Turn the lamp on at sunset", by_sun(true, 0, EVERY_DAY)),
        ("At sunrise turn on the lamp", by_sun(false, 0, EVERY_DAY)),
        ("Turn the lamp on at the sunset", by_sun(true, 0, EVERY_DAY)),
        (
            "Turn the lamp on every day at sunset.",
            by_sun(true, 0, EVERY_DAY),
        ),
        (
            "Turn on the lamp on weekdays at sunset",
            by_sun(true, 0, WORKDAYS),
        ),
        (
            "Turn the lamp on 30 minutes before sunset",
            by_sun(true, -30, EVERY_DAY),
        ),
        (
            "Half an hour before sunset, turn the lamp on",
            by_sun(true, -30, EVERY_DAY),
        ),
        (
            "Turn the lamp on an hour after the sunrise",
            by_sun(false, 60, EVERY_DAY),
        ),
        (
            "Turn the lamp on an hour and a half after sunset",
            by_sun(true, 90, EVERY_DAY),
        ),
        (
            "When the sun sets, turn the lamp on",
            by_sun(true, 0, EVERY_DAY),
        ),
        (
            "Turn the lamp on every day when the sun goes down",
            by_sun(true, 0, EVERY_DAY),
        ),
        (
            "Turn the lamp on when the sun rises on weekends",
            by_sun(false, 0, WEEKEND),
        ),
        (
            "Turn the lamp on tonight at sunset",
            sun_once(true, 0, today),
        ),
        (
            "Turn the lamp on tomorrow at sunrise",
            sun_once(false, 0, tomorrow),
        ),
        (
            "Schalte bei Sonnenuntergang die Lamp an",
            by_sun(true, 0, EVERY_DAY),
        ),
        (
            "Mach die Lamp eine halbe Stunde vor Sonnenuntergang an",
            by_sun(true, -30, EVERY_DAY),
        ),
        (
            "Schalte die Lamp an eine Stunde nach dem Sonnenaufgang",
            by_sun(false, 60, EVERY_DAY),
        ),
        (
            "Schalte die Lamp werktags zum Sonnenaufgang an",
            by_sun(false, 0, WORKDAYS),
        ),
        (
            "Schalte morgen bei Sonnenuntergang die Lamp an",
            sun_once(true, 0, tomorrow),
        ),
        (
            "Wenn die Sonne untergeht, schalte die Lamp an",
            by_sun(true, 0, EVERY_DAY),
        ),
        (
            "Sobald die Sonne aufgeht, soll die Lamp angehen",
            by_sun(false, 0, EVERY_DAY),
        ),
        (
            "Bei Sonnenuntergang soll die Lamp angehen",
            by_sun(true, 0, EVERY_DAY),
        ),
    ] {
        let wish = wanted_plan(text).unwrap_or_else(|| panic!("{text}"));
        assert_eq!(wish.start, start, "{text}");
        assert_eq!(wish.target.to_lowercase(), "lamp", "{text}");
        assert_eq!(
            (wish.does, wish.between),
            (PlanDoes::TurnsOn, None),
            "{text}"
        );
        assert!(is_about_plans(text), "{text}");
    }
    let wish = wanted_plan("Turn the lamp on for 10 minutes at sunset").unwrap();
    assert_eq!(wish.start, by_sun(true, 0, EVERY_DAY));
    assert_eq!(wish.does, PlanDoes::OnFor(600));
    for text in [
        "Turn the lamp on until sunset",
        "Turn the lamp on from sunset to 23:00",
        "Turn the lamp on after sunset",
        "Turn the lamp on shortly before sunset",
        "Turn the lamp on 4 hours before sunset",
        "Turn the lamp on for 10 minutes before sunset",
        "Turn the lamp on in 10 minutes after sunset",
        "Turn the lamp on at sunset and sunrise",
        "Turn the lamp on at sunset and off at sunrise",
        "Turn the lamp on at sunset at 22:00",
        "Turn the lamp on at sunset between 18:00 and 20:00",
        "Turn the lamp on at sunset when the door opens",
        "Turn the lamp on tomorrow morning at sunset",
        "Turn the lamp on at dusk",
        "Do not turn the lamp on at sunset",
        "Keep the lamp on while the sun sets",
        "When the sun shines, turn the lamp on",
        "When the sun sets and the door opens, turn the lamp on",
        "Schalte die Lampe bis Sonnenaufgang an",
        "Schalte die Lampe kurz vor Sonnenuntergang an",
        "Wenn die Sonne scheint, schalte die Lampe an",
        "Solange die Sonne aufgeht, schalte die Lampe an",
    ] {
        assert_eq!(wanted_plan(text), None, "{text}");
    }
}

#[test]
fn a_model_says_sunrise_and_sunset() {
    for (arguments, expected) in [
        (r#""when": "sunset""#, by_sun(true, 0, EVERY_DAY)),
        (
            r#""when": "At Sunrise", "is": "", "days": "Mon-Fri""#,
            by_sun(false, 0, WORKDAYS),
        ),
        (
            r#""when": "30 minutes before sunset", "days": "every day""#,
            by_sun(true, -30, EVERY_DAY),
        ),
        (
            r#""when": "1 hour after the sunrise", "days": ["Sat", "Sun"]"#,
            by_sun(false, 60, WEEKEND),
        ),
        (
            r#""when": "The sun", "is": "sets""#,
            by_sun(true, 0, EVERY_DAY),
        ),
        (
            r#""when": "Sonnenuntergang", "days": "tomorrow""#,
            sun_once(true, 0, OneDay::Ahead(1)),
        ),
    ] {
        let arguments = format!(r#"{{{arguments}, "what": "Pump", "does": "on"}}"#);
        let wish = wish(&arguments).map(|wish| wish.start);
        assert_eq!(wish, Ok(expected), "{arguments}");
    }
}

#[test]
fn everything_else_is_for_a_model() {
    for text in [
        "",
        "at 22:00",
        "Turn on the garden light",
        "Turn on at 22:00",
        "The garden light turns on at 22:00",
        "Do not turn the light on at 22:00",
        "Why does the light turn on at 22:00",
        "Turn the light on at 22:00?",
        "Turn the light on at 7",
        "Turn the light on at 22:00 if it is dark",
        "Turn the light on at 22:00 and off at 23:00",
        "Turn the light and the pump on at 22:00",
        "Turn the light, the pump on at 22:00",
        "Turn the light on at 22:00 and 23:00",
        "Turn the light on every other day at 22:00",
        "Turn the light on at 22:00 until 23:00",
        "Turn the light off for 10 minutes at 22:00",
        "Turn the light on for a while at 22:00",
        "Turn the light on at 22:00. Then lock the door",
        "Turn the pump on every day and Sunday at 6:30",
        "Turn the pump on every day except Sunday at 6:30",
        "Turn the pump on workdays, Monday at 6:30",
        "Schalte das Licht um 22 Uhr nicht aus",
        "Schalte um 22 Uhr niemals das Licht aus",
        "Schalte das Licht um 7 Uhr abends an",
        "Write a poem at 22:00",
        "ß İ at 22:00 \u{202e} on",
    ] {
        assert_eq!(wanted_plan(text), None, "{text}");
    }
    // A single time that is not clear.
    for text in [
        "Turn the light on tomorrow",
        "Turn the light on tonight",
        "Turn the light on tomorrow at 7",
        "Turn the light on tonight at 2",
        "Turn the light on tonight at 7 am",
        "Turn the light on this morning at 22:00",
        "Turn the light on today and tomorrow at 22:00",
        "Turn the light on on Monday and Friday at 22:00",
        "Turn the light on every day tomorrow at 22:00",
        "Turn the light on in 2 rooms",
        "Turn the light on in 10",
        "Turn the light on in 30 seconds",
        "Turn the light on in 2 days",
        "Turn the light on in 10 minutes at 22:00",
        "Turn the light on in 10 minutes tomorrow",
        "Turn the light on in an hour and a bit",
        "Turn the light on in 10 minutes if it is dark",
        "Turn the light on in 10 minutes between 8:00 and 9:00",
        "When the door opens, turn the light off in 10 minutes",
        "Do not turn the light on in 10 minutes",
        "Schalte das Licht am Morgen um 7 Uhr an",
        "Schalte das Licht jeden Morgen um 7 Uhr an",
        "Schalte das Licht heute und morgen um 7 Uhr an",
        "Schalte das Licht heute Nacht um 1 Uhr an",
        "Schalte heute Nacht das Licht um 1 Uhr an",
        "Schalte das Licht in der Küche an",
        "Schalte das Licht nicht morgen um 7 Uhr an",
    ] {
        assert_eq!(wanted_plan(text), None, "{text}");
    }
    let long = "turn the light on at 22:00 ".repeat(10_000);
    assert_eq!(wanted_plan(&long), None);
    assert!(!is_about_plans(&long));
}

#[test]
fn it_knows_what_shall_happen_by_itself() {
    for text in [
        "Turn the light on when the door opens",
        "Can you turn the light off at 10 pm?",
        "The pump should go on every morning by itself",
        "Make an automation for the hall",
        "Mach das Licht an, wenn die Tür aufgeht",
        "Wenn es dunkel ist, soll das Licht angehen",
        "Ich brauche eine Automatisierung für das Licht",
    ] {
        assert!(is_about_plans(text), "{text}");
    }
    for text in [
        "",
        "Turn on the garden light",
        "What is automation?",
        "Why do cats turn on their back when they sleep?",
        "How do I turn off my phone at 10 pm?",
        "I go to bed at 22:00",
        "Build me a tool that turns a light on when I press it",
        "Tell me a joke every day",
        "Was macht das Licht an, wenn es dunkel ist?",
    ] {
        assert!(!is_about_plans(text), "{text}");
    }
    assert!(asks_for_answer("Why is this on?") && asks_for_answer("Warum ist das an?"));
    assert!(!asks_for_answer("Ten minutes later"));
    assert!(!crate::is_wish_for_view("Make an automation for the hall"));
    assert!(!crate::is_wish_for_view("Ich brauche eine Automatisierung"));
}

#[test]
fn whoever_means_later_is_understood_in_doubt() {
    for text in [
        "Turn the lamp off at half past seven",
        "Turn the lamp off at 7",
        "Turn the lamp off at seven",
        "Turn the lamp on at sunset",
        "Schalte die lamp um halb acht aus",
        "Schalte die Lampe um acht aus",
        "Turn the lamp off in 10 minutes",
        "Turn the lamp off in 10min",
        "Turn the lamp off in a second",
        "lamp off at 10 pm",
        "lamp off 22:00",
        "lamp off 22.30",
        "Schalte die Lampe morgen aus",
        "Schalte die Lampe am Montag aus",
        "Schalte die Lampe in einer halben Stunde aus",
        "Schalte die Lampe später an",
        "Turn the lamp on tomorrow morning",
        "Turn the lamp on for 5 minutes",
        "Turn the lamp off when I go",
        "Turn the lamp off tonight",
        "Mach die Lampe an, wenn die Tür aufgeht",
    ] {
        assert!(may_be_later(text), "{text}");
        assert!(may_be_plan(text), "{text}");
    }
    for text in [
        "",
        "Turn on the light in the living room",
        "Turn on light 2 at the door",
        "Turn off the lamp",
        "Please switch the garden light off now",
        "Schalte das Licht im Bad um",
        "Schalte das Licht im Bad an",
        "Schalte bitte Lampe 2 im Wohnzimmer aus",
        "Mach das Licht vor der Tür an",
    ] {
        assert!(!may_be_later(text), "{text}");
        assert!(!may_be_plan(text), "{text}");
    }
    for text in ["What is on tonight?", "Tell me a joke tomorrow"] {
        assert!(!may_be_plan(text), "{text}");
    }
    assert!(names_state("lamp off") && names_state("Schalte das Licht an"));
    assert!(!names_state("The lamp in the hall"));
}

#[test]
fn a_wish_for_a_single_time_is_recognised() {
    for text in [
        "Turn the lamp off in 10 minutes",
        "Turn the lamp off in 10min",
        "Turn the lamp off in half an hour",
        "Turn the lamp on tomorrow morning",
        "Turn the lamp off tonight at 22:00",
        "Schalte die Lampe morgen um 7 Uhr an",
        "Schalte die Lampe in einer halben Stunde aus",
        "Schalte die Lampe heute Abend aus",
    ] {
        assert!(is_only_once(text), "{text}");
    }
    for text in [
        "",
        "Turn the lamp off at 22:00",
        "Turn the lamp off every morning, starting tomorrow",
        "Schalte die Lampe jeden Morgen an",
        "Schalte die Lampe morgens um 7 Uhr an",
        "Turn on the light in the kitchen for 10 minutes",
        "Turn the lamp in 2 rooms off at 22:00",
    ] {
        assert!(!is_only_once(text), "{text}");
    }
}
