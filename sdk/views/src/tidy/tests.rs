use super::*;
use crate::{format::most, guide::tests::written, tests::Random};

fn view(values: &str, computed: &str, content: &str, end: &str) -> String {
    format!(
        r#"{{"title":"T","blocks":["number","button"],"values":{{{values}}},"computed":{{{computed}}},"content":[{content}]{end}}}"#
    )
}

/// These elements become those.
fn becomes(content: &str, better: &str) {
    let values = r#""a":1,"b":2,"word":"","rows":[{"name":"","kind":"x","size":0,"on":false}]"#;
    let with = |content: &str| {
        let used = r#"{"text":"{a + b} {word} {count(rows)} {twice}"}"#;
        view(
            values,
            r#""twice":"a * 2""#,
            &format!("{content}{used}"),
            "",
        )
    };
    let tidied = tidy(&with(content)).unwrap_or_else(|| panic!("nothing changed: {content}"));
    assert_eq!(check(&tidied), check(&with(better)), "{tidied}");
    assert_eq!(tidy(&tidied), None, "once is enough");
}

fn stays(text: &str) {
    if let Err(refused) = check(text) {
        panic!("{text}\n{refused:?}");
    }
    assert_eq!(tidy(text), None, "{text}");
}

#[test]
fn a_field_that_nothing_reads_goes() {
    for field in [
        r#"{"number":"x","label":"X"},"#,
        r#"{"counter":"x","label":"X"},"#,
        r#"{"slider":"x","label":"X {x}","min":1,"max":5},"#,
        r#"{"choice":"x","label":"X","options":["1","2"]},"#,
        r#"{"input":"x","label":"X"},"#,
        // Two fields for the same value do not read it for each other.
        r#"{"number":"x","label":"X"},{"slider":"x","label":"X","min":1,"max":5},"#,
        r#"{"row":[{"card":"C","content":[{"number":"x","label":"X"}]}]},"#,
        r#"{"tabs":[{"tab":"C","content":[{"number":"x","label":"X"}]}]},"#,
    ] {
        let number = r#"{"number":"a","label":"A"},"#;
        becomes(&format!("{number}{field}"), number);
        let entries = r#"{"entries":"rows"},"#;
        becomes(&format!("{field}{entries}"), entries);
    }
}

#[test]
fn a_field_with_a_use_stays() {
    let shown = r#"{"number":"a","label":"A"},{"text":"{a}"}"#;
    for content in [
        // They only are what somebody writes down.
        r#"{"counter":"x","label":"X"},{"counter":"y","label":"Y"}"#,
        r#"{"input":"x","label":"X"}"#,
        r#"{"number":"x","label":"X"},{"timer":"t","mode":"up"}"#,
        &format!(r#"{{"input":"x","label":"X","lines":4}},{shown}"#),
        &format!(r#"{{"checkbox":"x","label":"X"}},{{"switch":"y","label":"Y"}},{shown}"#),
        // Something reads or changes them.
        &format!(r#"{{"choice":"x","label":"X","options":["1"]}},{{"note":"{{x}}"}},{shown}"#),
        &format!(r#"{{"input":"x","label":"X"}},{{"note":"n","if":"x"}},{shown}"#),
        &format!(r#"{{"input":"x","label":"X"}},{{"note":"{{number('x') + 1}}"}},{shown}"#),
        &format!(r#"{{"counter":"x","label":"X","do":"a = 0"}},{shown}"#),
        &format!(r#"{{"counter":"x","label":"X"}},{{"button":"B","do":"x = 0"}},{shown}"#),
        &format!(r#"{{"counter":"x","label":"X"}},{{"button":"B","do":"a = a + x"}},{shown}"#),
    ] {
        stays(&view("", "", content, ""));
    }
}

#[test]
fn buttons_next_to_a_field_stay() {
    for statements in [
        "a = a + 1",
        "a = a - 10",
        "a = 0",
        "a = 0; b = 0",
        "c = a; a = b; b = c",
        "a = random(1, 6)",
        "a = a * 2",
        "a = a / 2",
        "a = result",
        "a = a + result",
        "if (a > 9) { a = 0 }",
        "a = a / 100; b = 0",
    ] {
        for (computed, shown) in [
            (r#""result":"a * b + 1""#, "result"),
            (r#""result":"a + 1 + b""#, "result"),
            // The whole result is what comes next, and no step on the way.
            (
                r#""result":"a / 2","more":"a * 2","sum":"b + result + more""#,
                "sum",
            ),
        ] {
            let content = format!(
                r#"{{"number":"a","label":"A"}},{{"number":"b","label":"B"}},{{"button":"B","do":"{statements}"}},{{"text":"{{{shown}}} {{c}}"}}"#
            );
            stays(&view(r#""a":1,"b":2,"c":0"#, computed, &content, ""));
        }
    }
}

#[test]
fn a_button_does_not_repeat_a_step_of_the_calculation() {
    let values = r#""a":170,"b":70"#;
    let computed = r#""result":"b / (a / 100) / (a / 100)""#;
    let fields = r#"{"number":"a","label":"A"},{"number":"b","label":"B"}"#;
    let end = r#"{"text":"{result}"}"#;
    let without = check(&view(values, computed, &format!("{fields},{end}"), "")).unwrap();
    for statements in [
        "a = a / 100",
        "a /= 100;",
        "if (a > 0 && b > 0) { a = a / 100; }",
    ] {
        let button = format!(r#"{{"button":"B","do":"{statements}"}}"#);
        let text = view(values, computed, &format!("{fields},{button},{end}"), "");
        let tidied = tidy(&text).unwrap();
        assert_eq!(check(&tidied).unwrap(), without);
        assert!(tidied.contains(r#""blocks":["number"]"#));
        // Without a field, only the button can change the value.
        let alone = r#"{"number":"b","label":"B"}"#;
        stays(&view(
            values,
            computed,
            &format!("{alone},{button},{end}"),
            "",
        ));
    }
}

#[test]
fn a_button_without_an_effect_goes() {
    for statements in ["x = (x + 1) % 3", "if (a) { return; }", "x = a; x = b"] {
        let button = format!(r#"{{"button":"B","do":"{statements}"}},"#);
        let text = r#"{"text":"{a} {b}"}"#;
        let with = view(r#""a":1,"b":2,"x":0"#, "", &format!("{button}{text}"), "");
        let without = view(r#""a":1,"b":2"#, "", text, "");
        assert_eq!(check(&tidy(&with).unwrap()), check(&without));
    }
    for button in [
        r#"{"button":"B","do":"x = x + 1"},{"counter":"x","label":"X"}"#,
        r#"{"button":"B","do":"x = x + 1"},{"button":"C","do":"a = x"}"#,
        r#"{"list":"rows","content":[{"button":"B","do":"item.on = !item.on"},{"button":"C","do":"rows.remove(item)"}]}"#,
        r#"{"button":"B","do":"rows.clear()"},{"entries":"rows"}"#,
    ] {
        let values = r#""a":1,"x":0,"rows":[{"name":"a","on":true}]"#;
        let content = format!(r#"{button},{{"text":"{{a + x}} {{count(rows)}}"}}"#);
        stays(&view(values, "", &content, ""));
    }
}

#[test]
fn nothing_hides_itself() {
    for (element, condition) in [
        (r#"{"input":"word","label":"W""#, "word != ''"),
        (r#"{"input":"word","label":"W""#, "!word"),
        (r#"{"number":"a","label":"A""#, "a > 0"),
        (r#"{"slider":"a","label":"A","min":0,"max":9"#, "twice > 4"),
        (r#"{"counter":"a","label":"A""#, "a < 5"),
        (r#"{"timer":"a","mode":"up""#, "a == 0"),
        (r#"{"entries":"rows""#, "count(rows, item.on) > 0"),
        (r#"{"entries":"rows""#, "!item.name"),
        (
            r#"{"entries":"rows""#,
            "item.name != '' && length(item.name)",
        ),
    ] {
        becomes(
            &format!(r#"{element},"if":"{condition}"}},"#),
            &format!("{element}}},"),
        );
    }
    let row = |end: &str| {
        format!(r#"{{"list":"rows","content":[{{"input":"item.name","label":"N"{end}}}]}},"#)
    };
    becomes(&row(r#","if":"item.name == ''""#), &row(""));
}

#[test]
fn a_condition_with_a_meaning_stays() {
    for element in [
        r#"{"input":"word","label":"W","if":"a == 1"}"#,
        r#"{"input":"word","label":"W","if":"a == 1 && word != 'x'"}"#,
        r#"{"number":"a","label":"A","if":"a != b"}"#,
        r#"{"number":"a","label":"A","if":"a < now"}"#,
        // Without the condition, nobody could enter anything.
        r#"{"number":"a","label":"A","if":"a > 9","do":"a = 9"}"#,
        // Once is enough for these.
        r#"{"choice":"word","label":"W","options":["x","y"],"if":"word == ''"}"#,
        r#"{"checkbox":"on","label":"O","if":"!on"}"#,
        r#"{"entries":"rows","if":"!item.on"}"#,
        r#"{"entries":"rows","if":"item.kind == 'x'"}"#,
        r#"{"entries":"rows","if":"item.name != word"}"#,
        r#"{"entries":"rows","if":"item.size > 0"}"#,
        r#"{"entries":"rows","if":"!item.kind"}"#,
        r#"{"list":"rows","content":[{"text":"x"}],"if":"count(rows) > 0"}"#,
        r#"{"list":"rows","content":[{"number":"a","label":"A","if":"item.on"}]}"#,
        r#"{"text":"x","if":"a > 1"}"#,
    ] {
        let values = r#""a":1,"b":2,"word":"","on":false,"rows":[{"name":"","kind":"x","size":0,"on":false}]"#;
        let shown = r#"{"text":"{a + b} {word} {on} {count(rows)}"}"#;
        stays(&view(values, "", &format!("{element},{shown}"), ""));
    }
}

#[test]
fn every_timer_has_its_own_value() {
    let two = |second: &str| {
        let content = format!(
            r#"{{"timer":"t","mode":"down","seconds":60}},{{"timer":"{second}","mode":"down","seconds":30,"if":"t == 0"}},{{"text":"{{t}} {{t2}}"}}"#
        );
        view(r#""t":0,"t2":5"#, "", &content, "")
    };
    let tidied = tidy(&two("t")).unwrap();
    assert_eq!(check(&tidied), check(&two("t3")));
    assert_eq!(tidy(&tidied), None);
    stays(&two("t2"));
}

#[test]
fn only_the_timer_counts_its_seconds() {
    let with = |every: &str| {
        let content = r#"{"timer":"t","mode":"up"},{"text":"{t} {n}"}"#;
        let every = format!(r#","every second":"{every}""#);
        view(r#""t":0,"n":0"#, "", content, &every)
    };
    for every in ["t = t + 1", "if (n == 0) { t += 1 }", "t--"] {
        assert_eq!(check(&tidy(&with(every)).unwrap()), check(&with("")));
    }
    for every in ["n = n + 1", "t = t + 1; n = 2", "if (t > 60) { t = 0 }", ""] {
        stays(&with(every));
    }
}

#[test]
fn what_nobody_uses_is_forgotten() {
    let text = view(
        r#""a":1,"x":0,"gone":[{"n":1}]"#,
        r#""y":"x + 1","z":"y * 2""#,
        r#"{"text":"{a}"}"#,
        "",
    );
    let without = view(r#""a":1"#, "", r#"{"text":"{a}"}"#, "");
    assert_eq!(check(&tidy(&text).unwrap()), check(&without));
}

#[test]
fn a_view_never_becomes_empty() {
    let useless = r#"{"button":"B","do":"x = 1"},{"divider":true}"#;
    stays(&view(r#""x":0"#, "", useless, ""));
    for text in ["", "{}", "[1]", r#"{"title":"T","content":[]}"#] {
        assert_eq!(tidy(text), None);
    }
}

#[test]
fn whatever_a_model_writes_can_be_tidied() {
    let mut random = Random(17);
    let mut count = 0;
    for _ in 0..1500 {
        let text = written(&mut random, 1500);
        if let Some(tidied) = tidy(&text) {
            count += 1;
            assert!(
                !check(&tidied).unwrap().is_blank(),
                "{text}
{tidied}"
            );
            assert_eq!(
                tidy(&tidied),
                None,
                "{text}
{tidied}"
            );
        }
    }
    assert!(count > 100, "{count}");
}

#[test]
fn large_views_take_no_longer_than_they_should() {
    let chain: Vec<String> = (1..most::COMPUTED)
        .map(|at| format!(r#""c{at}":"c{} + 1""#, at - 1))
        .collect();
    let computed = format!(r#""c0":"1",{}"#, chain.join(","));
    let field = r#"{"number":"a","label":"A","if":"a > 1"},"#;
    let content = format!(r#"{}{{"text":"{{a}}"}}"#, field.repeat(most::ELEMENTS - 1));
    let tidied = tidy(&view("", &computed, &content, "")).unwrap();
    assert!(!tidied.contains("c0") && !tidied.contains("if"));
}
