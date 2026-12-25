use super::*;
use crate::{check, format::BLOCKS, tests::Random};

const START: &str = r#"{"title":"T","plan":"P","blocks":[],"values":{"a":1,"word":"x","on":false,"rows":[{"name":"","size":0,"done":false}],"others":[{"x":1},{"x":2}]},"computed":{"twice":"a * 2","all":"sum(rows, item.size)"},"content":["#;

/// Chooses the blocks that the content uses.
fn choosing(text: &str) -> String {
    let (_, content) = text.split_once(r#""content":"#).unwrap();
    let is_used = |block: &&&str| content.contains(&format!("\"{block}\":"));
    let used: Vec<&str> = BLOCKS.iter().filter(is_used).copied().collect();
    let chosen = format!("\"blocks\":[\"{}\"]", used.join("\",\""));
    text.replacen("\"blocks\":[]", &chosen.replace("[\"\"]", "[]"), 1)
}

fn first_wrong(text: &str) -> Option<usize> {
    let mut guide = Guide::new();
    text.bytes().position(|byte| !guide.add(&[byte]))
}

fn accepted(text: &str) {
    if let Some(at) = first_wrong(text) {
        panic!("{}<<<{}", &text[..at], &text[at..]);
    }
    let mut guide = Guide::new();
    assert!(guide.add(text.as_bytes()) && guide.is_complete());
    if let Err(refused) = check(text) {
        panic!("{text}\n{refused:?}");
    }
}

fn view(content: &str) -> String {
    choosing(&format!(
        "{START}{content},{{\"text\":\"{{a + word + on + twice + all + rows[0].size + others[0].x}}\"}}]}}"
    ))
}

#[test]
fn every_element_can_be_written() {
    for element in [
        r#"{"heading":"H {a}"}"#,
        r#"{"text": "{a} and {twice}", "if": "on"}, {"note":"ä→"}"#,
        r#"{"alert":"x","look":"warning","if":"a > 1"}"#,
        r#"{"facts":{"One":"{a}","Two":"\"{twice}\"\n"}}"#,
        r#"{"progress":"a","max":10}"#,
        r#"{"divider":true},{"big":"1"},{"badge":"{count(rows)}"}"#,
        r#"{"input":"word","label":"W","lines":3}"#,
        r#"{"number":"fresh","label":"A","min":-5,"max":9.5,"step":0.5},{"text":"{fresh}"}"#,
        r#"{"slider":"a","label":"A","min":0,"max":9,"do":"word = a"}"#,
        r#"{"checkbox":"on","label":"O"},{"switch":"on","label":"O"}"#,
        r#"{"choice":"word","label":"C","options":["x", "y"],"look":"menu"}"#,
        r#"{"button":"B","do":"a = 1","look":"danger","icon":"trash"}"#,
        r#"{"list":"rows","if":"!item.done","content":[{"checkbox":"item.done","label":"{item.name}"},{"button":"x","do":"rows.remove(item)"}],"empty":"-","across":3}"#,
        r#"{"table":"rows","columns":{"Name":"{item.name}"}}"#,
        r#"{"chart":"rows","label":"{item.name}: {size}","amount":"item.size / a"}"#,
        r#"{"row":[{"text":"x"},{"column":[{"text":"y"}]}]}"#,
        r#"{"card":"C","content":[{"text":"x"}]},{"section":"S","content":[{"text":"x"}]}"#,
        r#"{"tabs":[{"tab":"1","content":[{"text":"x"}]},{"tab":"2","content":[{"text":"x"}]}]}"#,
        r#"{"entries":"rows","empty":"-","if":"!item.done"}"#,
        r#"{"timer":"fresh","mode":"up","label":"T","laps":true,"do":"a += 1"}"#,
        r#"{"timer":"a","mode":"down","seconds":90}"#,
        r#"{"timer":"a","mode":"phases","label":"T","phases":{"One":90,"Two":"a * 60"}}"#,
        r#"{"counter":"a","label":"A","min":0,"max":9,"step":2,"do":"word = a"}"#,
        r#"{"list":"rows","content":[{"counter":"item.size","label":"{item.name}"}]}"#,
        r#"{"slides":"rows","front":"{item.name}","back":"{item.size}","empty":"-"}"#,
        r#"{"progress":"-(a + 1)","max":"twice"},{"text":"x","if":"!(count(rows) > 1)"}"#,
    ] {
        accepted(&view(element));
    }
}

#[test]
fn calculations_and_statements_can_be_written() {
    for calculation in [
        "a",
        "a+a*2-(a/twice)%3",
        "a ** 2 + 3^a - (a + 1)^ 2",
        "a > 1 && !on || word == 'x' ? 'yes' : 'no'",
        "on ? a : on ? 1 : 2",
        "count(rows)",
        "count(rows, item.done)",
        "sum(rows, item.size * a, item.done && size > 2)",
        "min(rows, size) + min(a, 2, 3)",
        "round(average(rows, size), 1) + '%'",
        "rows.length + length(rows) + length(word)",
        "rows[a - 1].name",
        "minutes(now) + time(now)",
        "-a + !on",
        "'a' + 'b'",
    ] {
        accepted(&view(&format!(r#"{{"text":"{{{calculation}}}"}}"#)));
    }
    for statements in [
        "a = 1; word = '';",
        "a += 1; a++; a -= 2; a *= 2; on = !on",
        "if (a > 1) { a = 0 } else if (on) { a = 2; } else { return } word = 'x'",
        "if (!word) { return; } rows.push({name: word, size: a, done: false}); word = ''",
        "rows.remove(item.done); rows.clear(); others = []",
        "rows.setAll({done: true, size: item.size + 1})",
        "a = random(1, 6) + random()",
    ] {
        accepted(&view(&format!(r#"{{"button":"B","do":"{statements}"}}"#)));
    }
}

#[test]
fn mistakes_cannot_be_written() {
    for (content, wrong) in [
        (r#"{"button":"","#, "\","),
        (r#"{"button":"B"}"#, "}"),
        (r#"{"shape":"B"}"#, "hape"),
        (r#"{"text":"x","label""#, "label"),
        (r#"{"note":"🙂"}"#, "🙂"),
        (r#"{"text":"{unknown}"}"#, "nknown"),
        (r#"{"text":"{rows}"}"#, "}\""),
        (r#"{"text":"{item.name}"}"#, "item"),
        (r#"{"text":"{random(1, 2)}"}"#, "andom"),
        (r#"{"text":"{a - 'x'}"}"#, "'x"),
        (r#"{"text":"{'x' * 2}"}"#, "* 2"),
        (r#"{"text":"{'x' ^ 2}"}"#, "^ 2"),
        (r#"{"text":"{a ** 'x'}"}"#, "'x"),
        (r#"{"text":"{a *** 2}"}"#, "* 2"),
        (r#"{"button":"B","do":"twice = 1"}"#, "twice"),
        (r#"{"button":"B","do":"return"}"#, "eturn"),
        (r#"{"button":"B","do":"rows.push({name: word})"}"#, "})"),
        (r#"{"button":"B","do":"rows.push({name word})"}"#, " word"),
        (r#"{"button":"B","do":"rows.setAll({size/2})"}"#, "/"),
        (r#"{"button":"B","do":"rows.remove(item)"}"#, ")\""),
        (r#"{"list":"a","#, "a\","),
        (
            r#"{"list":"rows","content":[{"list":"others""#,
            "list\":\"others",
        ),
        (r#"{"choice":"on","label":"","options":[]"#, "]"),
        (r#"{"text":"x"}}"#, "}"),
        (r#"{"entries":"a","#, "a\","),
        (r#"{"list":"rows","content":[{"entries":""#, "entries\":\""),
        (r#"{"list":"rows","content":[{"timer":""#, "timer\":\""),
        (r#"{"slides":"rows","front":"x"#, "x"),
        (r#"{"slides":"rows","front":"{item.name}","back":"x"#, "x"),
        (r#"{"timer":"a","mode":"phases","phases":{"One":"x"#, "x"),
        (r#"{"timer":"a","label":"#, "label"),
        (r#"{"timer":"a","mode":"up","seconds":"#, "seconds"),
        (r#"{"timer":"a","mode":"down","phases":"#, "phases"),
        (r#"{"timer":"a","mode":"down"}"#, "}"),
        // It would always look the same.
        (r#"{"progress":5"#, "5"),
        (r#"{"progress":"5"#, "5"),
        (r#"{"progress":"-(5"#, "5"),
        (r#"{"text":"x","if":"true"#, "ue"),
        (r#"{"text":"x","if":"'x'"#, "'x"),
        (r#"{"alert":"x"}"#, "}"),
        (r#"{"button":"B","do":"a = a;"#, ";"),
        (r#"{"button":"B","do":"if (on) { a = 1; a = a }"#, "}"),
    ] {
        let text = choosing(&format!("{START}{content}"));
        let at = text.rfind(wrong).unwrap();
        let found = first_wrong(&text).unwrap_or(text.len());
        assert!((at..at + 2).contains(&found), "{}", &text[..found]);
    }
}

/// Writes a random view, with pieces that are rare among random letters.
fn write(random: &mut Random, longest: usize, mut look: impl FnMut(&Guide)) {
    let pieces = [
        "\":",
        "\",\"",
        "{\"",
        "\"}",
        "},{\"",
        "[{\"",
        "\":[{\"",
        " ",
        " + ",
        " = ",
        "(",
        ")",
        "'",
        "{",
        "}",
        "a",
        "rows",
        "item.",
        "count(",
        "if (",
        ") { ",
        " } else ",
        "; ",
        ".push({",
        "list",
        "button",
        "computed",
        "row",
        "tabs",
        "do",
        "if",
        "ä",
        "日",
        "\u{3000}",
        "🙂",
        "\\\"",
        " ? ",
        " : ",
        "e",
        "input",
        "number",
        "every second",
        "remove(",
        "min(",
        ", ",
        "entries",
        "timer",
        "phases",
        "\"mode\":\"",
        "counter",
        "\",\"values\":{\"",
        "slides",
        "back",
        "alert",
        "progress",
        "a = a",
    ];
    let mut guide = Guide::new();
    if random.below(2) == 0 {
        let start = START.replace(
            "\"blocks\":[]",
            r#""blocks":["button","list","timer","slides"]"#,
        );
        assert!(guide.add(start.as_bytes()));
    } else if random.below(2) == 0 {
        assert!(guide.add(br#"{"title":"T","plan":"P","blocks":["entries","counter","button"]"#));
    }
    while !guide.is_complete() && guide.text.len() < longest {
        if random.below(3) > 0 {
            guide.add(pieces[random.below(pieces.len())].as_bytes());
        }
        if guide.is_complete() {
            break;
        }
        let start = random.below(256) as u8;
        let mut next = (0..=255u8).map(|byte| byte.wrapping_add(start));
        if !next.any(|byte| guide.add(&[byte])) {
            panic!("nothing follows: {}", String::from_utf8_lossy(&guide.text));
        }
        look(&guide);
    }
}

/// A complete random view.
pub(crate) fn written(random: &mut Random, longest: usize) -> String {
    let mut last = Guide::new();
    write(random, longest, |guide| last = guide.clone());
    last.close();
    String::from_utf8(last.text).unwrap()
}

#[test]
fn every_beginning_has_an_end_that_the_checker_accepts() {
    let mut random = Random(11);
    let mut most_goals = 0;
    let mut longest = 0;
    for round in 0..800 {
        let size = if round % 10 == 0 { 8000 } else { 1200 };
        let mut count = 0;
        write(&mut random, size, |guide| {
            most_goals = most_goals.max(guide.state.count);
            count += 1;
            if count % 23 != 0 && !guide.is_complete() {
                return;
            }
            let mut whole = guide.clone();
            let end = whole.close();
            longest = longest.max(end.len());
            let text = str::from_utf8(&whole.text).unwrap();
            assert!(whole.text.ends_with(&end) && whole.is_complete(), "{text}");
            if let Err(refused) = check(text) {
                panic!("{text}\n{refused:?}");
            }
        });
    }
    println!("{most_goals} goals, {longest} bytes to the end");
    assert!(most_goals < most::GOALS - 8);
    assert!(longest < 400);
}

#[test]
fn a_question_changes_nothing() {
    let mut random = Random(5);
    write(&mut random, 1000, |guide| {
        let mut asked = guide.clone();
        for piece in ["\"", "}", "a", "{\"text\"", "x\":", "ä"] {
            let is_allowed = asked.allows(piece.as_bytes());
            assert_eq!(asked.text, guide.text);
            assert_eq!(asked.clone().close(), guide.clone().close());
            assert_eq!(guide.clone().add(piece.as_bytes()), is_allowed);
        }
    });
}

#[test]
fn deep_views_fit() {
    let group = r#"{"tabs":[{"tab":"x","content":["#;
    let deep = "if (on) { ".repeat(4) + "return } else if (on) { a = " + &"on ? ".repeat(12);
    let mut guide = Guide::new();
    let text = choosing(&format!(
        "{START}{}{{\"button\":\"x\",\"do\":\"{deep}",
        group.repeat(4)
    ));
    assert!(guide.add(text.as_bytes()));
    assert!(!guide.allows(b"on ? "));
    assert!(guide.state.count < most::GOALS - 8);
    let whole = text + str::from_utf8(&guide.close()).unwrap();
    assert!(guide.is_complete());
    check(&whole).unwrap();
}

#[test]
fn a_value_needs_a_use_but_not_forever() {
    let start = r#"{"title":"T","plan":"P","blocks":[],"values":{"a":1,"b":2,"on":false},"computed":{"c":"a + 1"},"content":["#;
    for (content, is_enough) in [
        (r#"{"text":"{b + c}"}"#, true),
        (r#"{"text":"{b}"}"#, false),
        (r#"{"input":"b","label":"B"},{"text":"{c}"}"#, false),
        (r#"{"input":"b","label":"B"},{"text":"{c + b}"}"#, true),
        (r#"{"checkbox":"b","label":"B"},{"text":"{c}"}"#, true),
        (r#"{"counter":"b","label":"B"},{"text":"{c}"}"#, true),
        (r#"{"timer":"b","mode":"up"},{"text":"{c}"}"#, true),
        (r#"{"button":"B","do":"b = 1"},{"text":"{c}"}"#, false),
        (r#"{"button":"B","do":"b = b + 1"},{"text":"{c}"}"#, false),
        (r#"{"button":"B","do":"if (b > c) { on = b }"}"#, true),
        (r#"{"button":"B","do":"b = c; on = true"}"#, false),
    ] {
        let on = if content.contains("on = ") {
            ""
        } else {
            r#","if":"on"}"#
        };
        let content = match on {
            "" => String::from(content),
            _ => String::from(&content[..content.len() - 1]) + on,
        };
        let mut guide = Guide::new();
        assert!(guide.add(choosing(&format!("{start}{content}")).as_bytes()));
        assert_eq!(guide.allows(b"]"), is_enough, "{content}");
        if !is_enough {
            for _ in 0..most::PATIENCE {
                assert!(!guide.allows(b"]}"));
                assert!(guide.add(br#",{"divider":true}"#));
            }
        }
        assert!(guide.add(b"]}") && guide.is_complete(), "{content}");
    }
}

#[test]
fn chosen_blocks_have_to_appear() {
    let guide = |text: &str| {
        let mut guide = Guide::new();
        assert!(
            guide.add(br#"{"title":"T","plan":"P","blocks":["#),
            "{text}"
        );
        assert!(guide.add(text.as_bytes()), "{text}");
        guide
    };
    assert!(!guide("").allows(br#""text""#), "it only shows something");
    assert!(!guide(r#""timer","#).allows(br#""timer""#));

    let mut rows = guide(r#""entries","counter"],"values":{"a":1"#);
    assert!(!rows.allows(b"}"), "entries need a list");
    assert!(rows.add(br#","b":"#) && !rows.allows(b"2") && rows.allows(b"["));
    assert!(rows.add(br#"[{"x":0}]},"computed":{},"content":[{"text":"{a}"}"#));
    assert!(!rows.allows(b"]"));
    assert!(!rows.allows(br#",{"button""#), "it was not chosen");
    assert!(rows.add(br#",{""#));
    assert!(!rows.allows(b"text") && rows.allows(b"entries") && rows.allows(b"counter"));
    assert!(rows.add(br#"entries":"b"},{""#));
    assert!(
        rows.allows(b"text"),
        "it is free until the end is refused again"
    );
    assert!(rows.add(br#"card":"C","content":[{"counter":"a","label":"A"}]}]}"#));
    assert!(rows.is_complete());
}

#[test]
fn a_list_has_to_be_shown() {
    let start = r#"{"title":"T","plan":"P","blocks":[],"values":{"rows":[{"x":1}]},"computed":{"sum":"sum(rows, item.x)"},"content":["#;
    for (content, is_enough) in [
        (r#"{"text":"{sum}"}"#, false),
        (r#"{"button":"{sum}","do":"rows.push({x: 1})"}"#, false),
        (r#"{"list":"rows","content":[{"text":"{sum}"}]}"#, true),
        (r#"{"entries":"rows"},{"text":"{sum}"}"#, true),
        (r#"{"text":"{sum} {rows[0].x}"}"#, true),
    ] {
        let mut guide = Guide::new();
        assert!(
            guide.add(choosing(&format!("{start}{content}")).as_bytes()),
            "{content}"
        );
        assert_eq!(guide.allows(b"]"), is_enough, "{content}");
    }
}

#[test]
fn a_list_that_nobody_sees_gets_an_element() {
    let mut guide = Guide::new();
    assert!(guide.add(br#"{"title":"T","plan":"P","blocks":[],"values":{"rows":[{"x":1}]},"#));
    assert!(guide.add(br#""computed":{},"content":[{"text":"x"}"#) && !guide.allows(b"]"));
    assert!(guide.add(br#",{""#));
    assert!(!guide.allows(b"text") && !guide.allows(b"chart"));
    assert!(guide.add(br#"entries":"rows"}]}"#) && guide.is_complete());
}

#[test]
fn a_title_does_not_go_on_with_the_examples() {
    let mut guide = Guide::new();
    assert!(guide.add(br#"{"title":""#));
    assert!(!guide.allows(b"D"));
    assert!(guide.allows(b"Day") && guide.allows(b"E"));
    assert!(guide.add(b"Day"));
    assert!(guide.allows(b"s"));
}

#[test]
fn bars_and_columns_come_from_the_rows() {
    let start = r#"{"title":"T","plan":"P","blocks":[],"values":{"a":1,"rows":[{"x":1}]},"computed":{},"content":["#;
    for (content, is_right) in [
        (r#"{"chart":"rows","label":"X"#, false),
        (r#"{"chart":"rows","label":"{a"#, false),
        (
            r#"{"chart":"rows","label":"{item.x} and more","amount":"a"#,
            false,
        ),
        (
            r#"{"chart":"rows","label":"{item.x}","amount":"item.x * a"}"#,
            true,
        ),
        (r#"{"table":"rows","columns":{"X":"x"#, false),
        (
            r#"{"table":"rows","columns":{"X":"{item.x + a}","Y":"y"#,
            false,
        ),
        (r#"{"table":"rows","columns":{"X":"{item.x + a} m"}}"#, true),
    ] {
        let text = choosing(&format!("{start}{content}"));
        assert_eq!(first_wrong(&text).is_none(), is_right, "{content}");
    }
}

#[test]
fn what_happens_each_second_comes_last_and_can_be_stopped() {
    let whole = view(r#"{"text":"x"}"#);
    let start = whole.strip_suffix('}').unwrap();
    for (statements, is_right) in [
        ("if (on) { a = a + 1 }", true),
        ("if (!on && a > 0) { a -= 1 } else { a = 9 }; a += 1", true),
        ("a = a + 1", false),
        ("if (a > 0) { a = a - 1 }", false),
    ] {
        let text = format!(r#"{start},"every second":"{statements}"}}"#);
        assert_eq!(Guide::new().add(text.as_bytes()), is_right, "{statements}");
    }
    let mut guide = Guide::new();
    assert!(guide.add(br#"{"title":"T","plan":"P","blocks":[],"values":{"a":1},"computed":{},"#));
    assert!(guide.add(br#""content":[{"text":"{a}"}]"#));
    assert!(!guide.allows(b","), "nothing can be on");
}
