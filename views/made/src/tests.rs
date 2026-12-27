mod memory;

use super::*;
use evolos_views::{Guide, Rules, check};

const VALUES: &str = r#""a":1,"b":2.5,"word":"x","on":false,"rows":[{"name":"one","size":1,"done":false},{"name":"two","size":2,"done":true},{"name":"three","size":3,"done":false}],"others":[{"x":0}]"#;

pub fn made(content: &str) -> Made {
    let text = format!(
        r#"{{"title":"T","values":{{{VALUES}}},"computed":{{"half":"round(a / 2, 2)","same":"a"}},"content":[{content}]}}"#
    );
    open(&text)
}

pub fn open(text: &str) -> Made {
    let view = check(text).unwrap_or_else(|refused| panic!("{text}\n{refused:?}"));
    Made::new(view, 1_000_000.0, 7)
}

fn id(element: u16) -> Id {
    Id {
        element,
        row: 0,
        part: 0,
    }
}

/// The text of the first element.
fn first(made: &Made) -> String {
    match &made.tree()[0].what {
        Shown::Text(text) | Shown::Number { text, .. } | Shown::Input { text, .. } => text.clone(),
        other => panic!("{other:?}"),
    }
}

fn calculated(calculation: &str) -> String {
    first(&made(&format!(r#"{{"text":"{{{calculation}}}"}}"#)))
}

/// What a value contains after some statements.
fn after(statements: &str, calculation: &str) -> String {
    let mut made = made(&format!(
        r#"{{"text":"{{{calculation}}}"}},{{"button":"B","do":"{statements}"}}"#
    ));
    made.handle(Event::Press(id(1)));
    first(&made)
}

#[test]
fn calculations_give_what_people_expect() {
    for (calculation, expected) in [
        ("1 + 2 * 3", "7"),
        ("0.1 + 0.2", "0.3"),
        ("10 / 4", "2.5"),
        ("10 / 3", "3.33"),
        ("0.01 / 3", "0.00333"),
        ("7 % 3", "1"),
        ("-7 % 3", "-1"),
        ("0 - 0", "0"),
        ("1 / 0", "-"),
        ("0 / 0", "-"),
        ("sqrt(0 - 1)", "-"),
        ("pow(10, 400)", "-"),
        ("pow(10, 20)", "1.000e20"),
        ("round(2.5)", "3"),
        ("round(1.005, 2)", "1.01"),
        ("round(5, 2)", "5.00"),
        ("half", "0.50"),
        ("half + 'x'", "0.50x"),
        ("half * 4", "2"),
        ("floor(10 / 3 * 3)", "10"),
        ("floor(1 / 3 * 3)", "1"),
        ("10 / 3 * 3 == 10", "yes"),
        ("floor(1000 / 7 * 7)", "1000"),
        ("floor(2.999999)", "2"),
        ("floor(1000000000000.5)", "1000000000000"),
        ("ceil(0.1 * 3 * 10)", "3"),
        ("0.1 + 0.2 - 0.3 == 0", "yes"),
        ("0.1 + 0.2 > 0.3", "no"),
        ("0.1 + 0.2 <= 0.3", "yes"),
        ("0.1 + 0.2 - 0.3 ? 'left' : 'nothing'", "nothing"),
        ("0.3 % 0.1", "0"),
        ("(10 / 3) % (1 / 3)", "0"),
        ("100000000000001 % 7", "3"),
        ("rows[0.7 * 10 - 5].name", "three"),
        ("fixed(2, 1)", "2.0"),
        ("fixed(0 - 0.001, 1)", "0.0"),
        ("floor(0.7 * 10)", "7"),
        ("ceil(1.2)", "2"),
        ("abs(0 - 3)", "3"),
        ("min(a, b, 9)", "1"),
        ("max(a, b)", "2.5"),
        ("'1' + '2'", "12"),
        ("'n' + a + b", "n12.5"),
        ("number('1,5') + 1", "2.5"),
        ("number('x')", "-"),
        ("number('')", "0"),
        ("a == '1'", "yes"),
        ("word == 'X '", "yes"),
        ("word != 'y'", "yes"),
        ("on == false", "yes"),
        ("'b' > 'A'", "yes"),
        ("'10' > '9'", "yes"),
        ("a > 0 && b > 0", "yes"),
        ("on && 'text'", ""),
        ("on || word", "x"),
        ("!on ? 'then' : 'else'", "then"),
        ("length('äöü')", "3"),
        ("upper('ä')", "Ä"),
        ("trim('  x ') + '.'", "x."),
        ("contains('Abc', 'BC')", "yes"),
        ("count(rows)", "3"),
        ("count(rows, item.done)", "1"),
        ("sum(rows, item.size)", "6"),
        ("sum(rows, size * a, !done)", "4"),
        ("average(rows, size)", "2"),
        ("average(rows, size, size > 5)", "-"),
        ("min(rows, size)", "1"),
        ("max(rows, size)", "3"),
        ("count(others)", "0"),
        ("rows[1].name", "two"),
        ("rows[3].name", ""),
        ("rows[0 - 1].name", ""),
        ("rows[0 / 0].name", ""),
        ("minutes(65)", "1:05"),
        ("minutes(3723)", "1:02:03"),
        ("minutes(0 - 5)", "-0:05"),
        ("minutes(1 / 0)", "-"),
        ("time(now)", "13:46"),
        ("date(now)", "1970-01-12"),
        ("days('2024-03-01') - days('2024-02-28')", "2"),
        ("days('1.3.2023') - days('28.2.2023')", "1"),
        ("date(days('2024-02-29') * 86400)", "2024-02-29"),
        ("days('2023-02-29')", "-"),
        ("days('0-0-0')", "-"),
        ("date('1.3.24')", "2024-03-01"),
        ("date('24-03-01')", "2024-03-01"),
        ("date('29.2.00')", "2000-02-29"),
        ("date('1.3.99')", "2099-03-01"),
        ("date('1.3.100')", "0100-03-01"),
        ("date('x')", "-"),
    ] {
        assert_eq!(calculated(calculation), expected, "{calculation}");
    }
}

#[test]
fn statements_change_values() {
    for (statements, calculation, expected) in [
        ("a = 5", "a", "5"),
        ("a += 2; a *= 3; a--", "a", "8"),
        ("a = 4; b = half", "b", "2"),
        ("on = !on", "on", "yes"),
        (
            "if (a > 5) { a = 0 } else if (a == 1) { a = 9 } else { a = 8 }",
            "a",
            "9",
        ),
        ("a = 2; if (a == 2) { return; } a = 3", "a", "2"),
        ("a = '3'; a = a + 1", "a", "4"),
        ("a = ''; a = a + 1", "a", "1"),
        ("word = ''; word = word + 7; word = word + 8", "word", "78"),
        ("a = ''", "(on ? b : a) + 5 + 3", "8"),
        ("a = ''", "(a || a) + 5 + 3", "8"),
        ("a = ''", "same + 5 + 3", "8"),
        ("a = ''", "a + 'x'", "x"),
        ("rows.setAll({size: ''})", "rows[0].size + 5 + 3", "8"),
        (
            "rows.setAll({size: ''})",
            "sum(rows, item.size + 5 + 3)",
            "24",
        ),
        (
            "rows.setAll({size: ''})",
            "average(rows, item.size + 5 + 3)",
            "8",
        ),
        ("rows.setAll({name: ''})", "rows[0].name + 5 + 3", "53"),
        (
            "rows.setAll({size: 0.1}); rows.push({size: 0 - 0.3})",
            "sum(rows, size) == 0",
            "yes",
        ),
        (
            "rows.push({name: word, size: '4', done: on})",
            "sum(rows, size)",
            "10",
        ),
        (
            "others.push({x: 5}); others.push({x: 6})",
            "others[1].x",
            "6",
        ),
        ("rows.remove(item.done)", "count(rows)", "2"),
        ("rows.clear()", "count(rows)", "0"),
        (
            "rows.setAll({size: item.size * 2})",
            "sum(rows, size)",
            "12",
        ),
        ("a = random(3, 3)", "a", "3"),
        ("a = random(0)", "a", "0"),
    ] {
        assert_eq!(after(statements, calculation), expected, "{statements}");
    }
}

#[test]
fn an_empty_number_of_a_row_counts_as_nothing() {
    let mut made = made(
        r#"{"list":"rows","content":[{"number":"item.size"},{"text":"{item.size + 5 + 3}"},{"button":"B","do":"a = item.size + 5 + 3"}]},{"text":"{a}"}"#,
    );
    let in_row = |element| Id {
        element,
        row: 1,
        part: 0,
    };
    made.handle(Event::Edit(in_row(1), String::new()));
    made.handle(Event::Press(in_row(3)));
    let tree = made.tree();
    let Shown::List { rows, .. } = &tree[0].what else {
        panic!()
    };
    assert_eq!(rows[0].content[1].what, Shown::Text("8".into()));
    assert_eq!(tree[1].what, Shown::Text("8".into()));
}

#[test]
fn chance_stays_in_its_limits() {
    let mut made = made(
        r#"{"text":"{a}"},{"button":"B","do":"a = random(1, 6); b = random(); on = b >= 0 && b < 1"},{"text":"{on}"}"#,
    );
    let mut seen = [0; 7];
    for _ in 0..600 {
        made.handle(Event::Press(id(1)));
        seen[first(&made).parse::<usize>().unwrap()] += 1;
        assert_eq!(made.tree()[2].what, Shown::Text("yes".into()));
    }
    assert!(seen[0] == 0 && seen[1..].iter().all(|count| *count > 60));
}

#[test]
fn typed_text_stays_as_it_was_typed() {
    let mut made = made(
        r#"{"number":"a","label":"A","min":5,"max":100},{"text":"{a * 2}"},{"button":"B","do":"a = 7"},{"input":"word"}"#,
    );
    let mut type_text = |text: &str| {
        made.handle(Event::Edit(id(0), text.into()));
        let Shown::Text(twice) = &made.tree()[1].what else {
            panic!()
        };
        (first(&made), twice.clone())
    };
    let pair = |one: &str, other: &str| (one.to_string(), other.to_string());
    assert_eq!(type_text("7."), pair("7.", "14"));
    assert_eq!(type_text("7,5"), pair("7,5", "15"));
    assert_eq!(type_text("x-7y"), pair("7", "14"));
    assert_eq!(type_text(""), pair("", "0"));
    assert_eq!(type_text("500"), pair("100", "200"));
    assert_eq!(type_text("2"), pair("2", "4"));
    made.handle(Event::Edit(id(3), "a\nb".into()));
    assert_eq!(first(&made), "5");
    assert_eq!(
        made.tree()[3].what,
        Shown::Input {
            label: String::new(),
            text: "a b".into(),
            lines: 1
        }
    );
    made.handle(Event::Edit(id(0), "7.0".into()));
    made.handle(Event::Press(id(2)));
    assert_eq!(first(&made), "7");
}

#[test]
fn numbers_move_in_steps() {
    let mut made = made(
        r#"{"number":"b","min":0,"max":2.7,"step":0.1},{"slider":"a","min":1,"max":10,"step":2,"do":"b = 0"},{"number":"a"}"#,
    );
    for expected in ["2.6", "2.7", "2.7"] {
        made.handle(Event::More(id(0)));
        assert_eq!(first(&made), expected);
    }
    made.handle(Event::Less(id(0)));
    assert_eq!(first(&made), "2.6");
    for (value, expected) in [(5.9, 5.0), (-9.0, 1.0), (99.0, 10.0), (f64::NAN, 10.0)] {
        made.handle(Event::Slide(id(1), value));
        let Shown::Slider { value, .. } = made.tree()[1].what else {
            panic!()
        };
        assert_eq!(value, expected);
    }
    assert_eq!(first(&made), "0");
}

#[test]
fn choices_and_switches_change_values() {
    let mut made = made(
        r#"{"choice":"a","options":["1","2"]},{"choice":"word","options":["x","y"],"do":"on = true"},{"switch":"on"},{"text":"{a + 1}{word}"}"#,
    );
    made.handle(Event::Choose(id(0), 1));
    made.handle(Event::Choose(id(1), 1));
    made.handle(Event::Choose(id(1), 2));
    let tree = made.tree();
    assert!(matches!(
        tree[0].what,
        Shown::Choice {
            chosen: Some(1),
            ..
        }
    ));
    assert!(matches!(
        tree[1].what,
        Shown::Choice {
            chosen: Some(1),
            ..
        }
    ));
    assert!(matches!(tree[2].what, Shown::Switch { is_on: true, .. }));
    assert_eq!(tree[3].what, Shown::Text("3y".into()));
    made.handle(Event::Press(id(2)));
    assert!(matches!(
        made.tree()[2].what,
        Shown::Switch { is_on: false, .. }
    ));
}

#[test]
fn rows_keep_their_keys() {
    let mut made = made(
        r#"{"list":"rows","if":"!item.done","content":[{"checkbox":"item.done","label":"{item.name}"},{"button":"x","do":"rows.remove(item); a = 5"}],"empty":"none"},{"text":"{a}"}"#,
    );
    let rows = |made: &Made| match &made.tree()[0].what {
        Shown::List { rows, empty, .. } => {
            (rows.iter().map(|row| row.key).collect(), empty.clone())
        }
        other => panic!("{other:?}"),
    };
    let (keys, empty): (Vec<u32>, String) = rows(&made);
    assert_eq!((keys.len(), empty.as_str()), (2, ""));
    let in_row = |element, row| Id {
        element,
        row,
        part: 0,
    };
    made.handle(Event::Press(in_row(1, keys[0])));
    assert_eq!(rows(&made).0, keys[1..]);
    // The row is hidden now, and the other one does not exist.
    made.handle(Event::Press(in_row(2, keys[0])));
    made.handle(Event::Press(in_row(2, 99)));
    made.handle(Event::Press(id(2)));
    assert_eq!(made.tree()[1].what, Shown::Text("1".into()));
    made.handle(Event::Press(in_row(2, keys[1])));
    assert_eq!(rows(&made), (vec![], "none".into()));
    assert_eq!(made.tree()[1].what, Shown::Text("5".into()));
}

#[test]
fn groups_show_what_is_open() {
    let mut made = made(
        r#"{"tabs":[{"tab":"1","content":[{"text":"x"},{"text":"y"}]},{"tab":"2","content":[{"button":"B","do":"a = 9"}]}]},{"section":"S","content":[{"text":"{a}"}]},{"row":[{"text":"no","if":"on"},{"text":"yes","if":"!on"}]}"#,
    );
    made.handle(Event::Choose(id(0), 5));
    made.handle(Event::Choose(id(0), 1));
    let tree = made.tree();
    let Shown::Tabs {
        chosen, content, ..
    } = &tree[0].what
    else {
        panic!()
    };
    assert_eq!((*chosen, content.len(), content[0].id), (1, 1, id(3)));
    made.handle(Event::Press(id(3)));
    let section = |is_open, content| Shown::Section {
        title: "S".into(),
        is_open,
        content,
    };
    let nine = Node {
        id: id(5),
        what: Shown::Text("9".into()),
    };
    assert_eq!(made.tree()[1].what, section(true, vec![nine]));
    made.handle(Event::Press(id(4)));
    assert_eq!(made.tree()[1].what, section(false, vec![]));
    assert_eq!(
        made.tree()[2].what,
        Shown::Row(vec![Node {
            id: id(8),
            what: Shown::Text("yes".into())
        }])
    );
}

#[test]
fn tables_charts_and_progress_show_lists() {
    let made = made(
        r#"{"table":"rows","columns":{"N":"{name}","S":"{size}"},"if":"size > 1"},{"chart":"rows","label":"{name}","amount":"size / a"},{"progress":"a","max":4},{"progress":"0 / 0"},{"facts":{"F":"{b}"}}"#,
    );
    let tree = made.tree();
    let Shown::Table { titles, rows, .. } = &tree[0].what else {
        panic!()
    };
    assert_eq!(titles, &["N", "S"]);
    assert_eq!(rows, &[["two", "2"], ["three", "3"]]);
    let Shown::Chart { bars, .. } = &tree[1].what else {
        panic!()
    };
    assert_eq!((bars.len(), bars[2].amount), (3, 3.0));
    assert_eq!(tree[2].what, Shown::Progress(0.25));
    assert_eq!(tree[3].what, Shown::Progress(0.0));
    assert_eq!(tree[4].what, Shown::Facts(vec![("F".into(), "2.5".into())]));
}

#[test]
fn rows_with_the_same_label_share_a_bar() {
    let made = made(
        r#"{"chart":"rows","label":"{item.size > 1 ? 'large' : 'small'}","amount":"item.size + 0.1"}"#,
    );
    let Shown::Chart { bars, .. } = &made.tree()[0].what else {
        panic!()
    };
    let bars: Vec<_> = bars.iter().map(|bar| (&*bar.label, bar.amount)).collect();
    assert_eq!(bars, [("small", 1.1), ("large", 5.2)]);
}

#[test]
fn a_counter_moves_in_its_range() {
    let mut made = made(
        r#"{"counter":"a","label":"{word}","min":0,"max":2,"do":"b = a"},{"text":"{b}"},{"list":"rows","content":[{"counter":"item.size","step":5}]}"#,
    );
    let count = |made: &Made| match &made.tree()[0].what {
        Shown::Counter { text, label, .. } => format!("{label} {text}"),
        other => panic!("{other:?}"),
    };
    for (event, expected) in [
        (Event::Less(id(0)), "x 0"),
        (Event::Less(id(0)), "x 0"),
        (Event::More(id(0)), "x 1"),
        (Event::More(id(0)), "x 2"),
        (Event::More(id(0)), "x 2"),
        (Event::Press(id(0)), "x 2"),
    ] {
        made.handle(event);
        assert_eq!(count(&made), expected);
    }
    assert_eq!(made.tree()[1].what, Shown::Text("2".into()));
    let Shown::List { rows, .. } = &made.tree()[2].what else {
        panic!()
    };
    let last = rows[2].content[0].id;
    made.handle(Event::Less(last));
    let Shown::List { rows, .. } = &made.tree()[2].what else {
        panic!()
    };
    assert!(matches!(&rows[2].content[0].what, Shown::Counter { text, .. } if text == "-2"));
}

#[test]
fn seconds_pass_while_the_view_is_open() {
    let mut made = open(
        r#"{"title":"T","values":{"a":0,"start":0},"every second":"a += 1","content":[{"text":"{a}"},{"button":"B","do":"start = now"},{"text":"{now - start}"}]}"#,
    );
    assert!(made.needs_time());
    for (now, expected) in [
        (1_000_000.9, "0"),
        (1_000_001.1, "1"),
        (1_000_004.0, "4"),
        (1_000_900.0, "5"),
        (1_000_000.0, "5"),
        (1_000_001.0, "6"),
        (f64::NAN, "6"),
        (f64::INFINITY, "6"),
        (-1e300, "6"),
        (1e300, "7"),
    ] {
        made.handle(Event::Time(now));
        assert_eq!(first(&made), expected, "{now}");
    }
    made.handle(Event::Time(50.0));
    made.handle(Event::Press(id(1)));
    made.handle(Event::Time(53.0));
    assert_eq!(made.tree()[2].what, Shown::Text("3".into()));
    assert!(!open(r#"{"title":"T","content":[{"text":"x"}]}"#).needs_time());
    assert!(open(r#"{"title":"T","content":[{"text":"{time(now)}"}]}"#).needs_time());
}

#[test]
fn a_full_list_is_shown_completely() {
    let mut made = made(
        r#"{"button":"B","do":"others.push({x: count(others)}); others.push({x: 1})"},{"list":"others","content":[{"row":[{"checkbox":"on","label":"{item.x}"},{"counter":"item.x"},{"button":"C","do":"others.remove(item)"}]}]},{"text":"end"}"#,
    );
    for _ in 0..300 {
        made.handle(Event::Press(id(0)));
    }
    let tree = made.tree();
    let Shown::List { rows, .. } = &tree[1].what else {
        panic!()
    };
    assert_eq!(rows.len() + 3, state::MOST_ROWS);
    assert_eq!(tree[2].what, Shown::Text("end".into()));
}

#[test]
fn growing_values_reach_a_limit() {
    let mut made = open(
        r#"{"title":"T","values":{"t":"xy","rows":[{"t":""}]},"every second":"t = t + t; rows.push({t: t}); rows.push({t: t}); rows.setAll({t: item.t + t})","content":[{"list":"rows","content":[{"text":"{t}{t}{t}"},{"text":"{sum(rows, length(item.t))}"}]}]}"#,
    );
    let began = std::time::Instant::now();
    for second in 0..400 {
        made.handle(Event::Time(1_000_001.0 + f64::from(second)));
    }
    let (events, began) = (began.elapsed(), std::time::Instant::now());
    let size = format!("{:?}", made.tree()).len();
    println!(
        "{events:?} for 400 events, {:?} for {size} bytes",
        began.elapsed()
    );
    assert!(size < 8_000_000);
}

struct Random(u64);

impl Random {
    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % count
    }
}

/// Writes any view that the guide allows.
fn any_view(random: &mut Random) -> String {
    let pieces = [
        "\":",
        "\",\"",
        "{\"",
        "\"}",
        "},{\"",
        "\":[{\"",
        " + ",
        " / ",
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
        "sum(",
        "if (",
        ") { ",
        "; ",
        ".push({",
        "list",
        "button",
        "row",
        "tabs",
        "do",
        "if",
        " ? ",
        " : ",
        "input",
        "number",
        "slider",
        "9",
        "every second",
        "now",
        "random(",
        "chart",
        "date(",
        "round(",
        ".setAll({",
        ".remove(",
        "entries",
        "counter",
        "timer",
        "phases",
        "slides",
        "chart",
    ];
    let mut guide = Guide::new();
    let mut text = Vec::new();
    let all = [
        [
            r#""entries","counter","timer","button""#,
            r#""slides","list","slider","input""#,
        ],
        [
            r#""table","chart","progress","number""#,
            r#""checkbox","switch","choice","button""#,
        ],
    ];
    let blocks = all[random.below(2)][random.below(2)];
    let start = format!(r#"{{"title":"T","plan":"P","blocks":[{blocks}],"values":{{{VALUES}}}"#);
    assert!(guide.add(start.as_bytes()));
    text.extend(start.bytes());
    let size = 300 + random.below(2500);
    while !guide.is_complete() && text.len() < size {
        let piece = pieces[random.below(pieces.len())].as_bytes();
        if random.below(4) > 0 && guide.add(piece) {
            text.extend(piece);
        } else {
            let byte = random.below(256) as u8;
            if guide.add(&[byte]) {
                text.push(byte);
            }
        }
    }
    text.extend(guide.close());
    String::from_utf8(text).unwrap()
}

fn ids(nodes: &[Node], found: &mut Vec<Id>) {
    for node in nodes {
        found.push(node.id);
        match &node.what {
            Shown::Row(content)
            | Shown::Column(content)
            | Shown::Card { content, .. }
            | Shown::Section { content, .. }
            | Shown::Tabs { content, .. } => ids(content, found),
            Shown::List { rows, .. } => rows.iter().for_each(|row| ids(&row.content, found)),
            _ => {}
        }
    }
}

#[test]
fn no_view_and_no_event_can_break_it() {
    let mut random = Random(3);
    let mut changes = 0;
    let texts = [
        "",
        "7",
        "-1,5",
        "99999999999999999999",
        "ä\n\0",
        "2024-02-29",
    ];
    let numbers = [0.0, -1.0, 1e308, f64::NAN, f64::NEG_INFINITY, 3.7];
    for _ in 0..300 {
        let text = any_view(&mut random);
        let view = check(&text).unwrap_or_else(|refused| panic!("{text}\n{refused:?}"));
        let mut made = Made::new(view, numbers[random.below(6)], 1);
        for _ in 0..40 {
            let tree = made.tree();
            let mut all = vec![Id {
                element: random.below(70_000) as u16,
                row: random.below(5) as u32,
                part: random.below(256) as u8,
            }];
            ids(&tree, &mut all);
            let id = all[random.below(all.len())];
            made.handle(match random.below(8) {
                0 => Event::Edit(id, texts[random.below(6)].into()),
                1 => Event::More(id),
                2 => Event::Less(id),
                3 => Event::Slide(id, numbers[random.below(6)]),
                4 => Event::Choose(id, random.below(4)),
                5 => Event::Time(numbers[random.below(6)] + random.below(30) as f64),
                _ => Event::Press(id),
            });
            changes += usize::from(made.tree() != tree);
        }
    }
    println!("{changes} changes");
    assert!(changes > 200);
}
