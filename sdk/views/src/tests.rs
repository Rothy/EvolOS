use crate::{
    check,
    description::{Expression, Operator, Piece, Single, Start, Statement, Target, What},
    format::most,
};

/// A view with these elements, in which the usual names exist.
fn view(content: &str) -> String {
    format!(
        r#"{{"title":"T","values":{{"a":1,"b":2.5,"word":"x","on":false,"rows":[{{"name":"","size":0,"done":false}}],"others":[{{"x":1}}]}},"computed":{{"twice":"a * 2"}},"content":[{content}]}}"#
    )
}

/// A view with one button that does this.
fn button(statements: &str) -> String {
    view(&format!(r#"{{"button":"B","do":"{statements}"}}"#))
}

fn shows(expression: &str) -> String {
    view(&format!(r#"{{"text":"{{{expression}}}"}}"#))
}

fn accepted(text: &str) {
    if let Err(refused) = check(text) {
        panic!("{text}\n{refused:?}");
    }
}

/// The sentence for the model.
fn reason(text: &str) -> String {
    match check(text) {
        Ok(_) => panic!("accepted: {text}"),
        Err(refused) => {
            assert!(refused.user.ends_with('.') && refused.user.len() < 60);
            refused.model
        }
    }
}

#[test]
fn every_element_is_understood() {
    for element in [
        r#"{"heading":"H {a}"}"#,
        r#"{"text":"{a} and {b}"}"#,
        r#"{"note":"n"}"#,
        r#"{"big":"{a}"}"#,
        r#"{"badge":"{count(rows)}"}"#,
        r#"{"alert":"x","look":"warning"}"#,
        r#"{"facts":{"One":"{a}","Two":2}}"#,
        r#"{"progress":"a","max":10}"#,
        r#"{"divider":true}"#,
        r#"{"input":"word","label":"W","lines":3}"#,
        r#"{"number":"a","label":"A","min":0,"max":"9","step":0.5}"#,
        r#"{"slider":"a","label":"A","min":0,"max":9,"do":"b = a"}"#,
        r#"{"checkbox":"on","label":"O"}"#,
        r#"{"switch":"on","label":"O"}"#,
        r#"{"choice":"word","label":"C","options":["x","y",3],"look":"menu"}"#,
        r#"{"button":"B","do":"a = 1","look":"danger","icon":"trash"}"#,
        r#"{"list":"rows","content":[{"checkbox":"item.done","label":"{item.name}"}],"empty":"-","across":3}"#,
        r#"{"table":"rows","columns":{"Name":"{item.name}"}}"#,
        r#"{"chart":"rows","label":"{item.name}","amount":"item.size"}"#,
        r#"{"row":[{"text":"x"},{"column":[{"text":"y"}]}]}"#,
        r#"{"card":"C","content":[{"text":"x"}]}"#,
        r#"{"section":"S","content":[{"text":"x"}],"if":"on"}"#,
        r#"{"tabs":[{"tab":"1","content":[{"text":"x"}]},{"tab":"2","content":[]}]}"#,
        r#"{"entries":"rows","empty":"-","if":"!item.done"}"#,
        r#"{"timer":"a","label":"T","seconds":"b * 60","laps":true,"do":"b = 0"}"#,
        r#"{"timer":"a","mode":"phases","phases":{"One":90,"Two":"b * 60"}}"#,
        r#"{"counter":"a","label":"A","min":0,"max":9,"step":2,"do":"b = a"}"#,
        r#"{"list":"rows","content":[{"counter":"item.size","label":"{item.name}"}]}"#,
        r#"{"slides":"rows","front":"{item.name}","back":"{item.size}","empty":"-"}"#,
    ] {
        accepted(&view(element));
    }
}

#[test]
fn the_example_in_the_readme_is_valid() {
    let (_, example) = include_str!("../README.md").split_once("```json").unwrap();
    accepted(example.split_once("```").unwrap().0);
}

#[test]
fn harmless_variants_are_accepted() {
    for text in [
        &view(r#"{"slider":"a","label":"x","min":5,"max":5}"#),
        &view(r#"{"number":"a","label":"x","min":9,"max":5}"#),
        // Text around it, another order, missing optional parts.
        &format!("Here it is:\n```json\n{}\n```", view(r#"{"text":"x"}"#)),
        r#"{"content":[{"label":"A","number":"a"}],"title":"T"}"#,
        r#"{"title":"T","values":null,"computed":{},"every second":"","content":[{"text":1}]}"#,
        r#"{"title":"T","values":{"a":null},"content":[{"text":"{a}","if":""}]}"#,
        // A list without fields gets the ones of the button.
        r#"{"title":"T","values":{"l":[]},"content":[{"button":"B","do":"l.push({x: 1, y: (2)})"},{"list":"l","content":[{"text":"{item.x} {item.y}"}]}]}"#,
        r#"{"title":"T","values":{"l":[{}],"x":1},"content":[{"button":"B","do":"l.push({x, y: 2})"},{"table":"l","columns":{"Y":"{item.y}"}}]}"#,
        // A value that is also computed is only computed.
        r#"{"title":"T","values":{"a":1,"b":0},"computed":{"b":"a + 1","a":"a"},"content":[{"text":"{b}"}]}"#,
        r#"{"title":"T","values":{},"content":[{"card":[{"text":"x"}]}]}"#,
        &view(r#"{"progress":5}"#),
        &view(r#"{"button":"B","do":["a = 1","b = 2"]}"#),
        &view(r#"{"button":"Add 🎉","do":"a = 1"}"#),
        // The name of a field is enough where nothing else has it.
        &view(r#"{"list":"rows","content":[{"text":"{name}"},{"number":"size","label":"S"}]}"#),
    ] {
        accepted(text);
    }
    let view = check(&view(r#"{"button":"Add 🎉","do":"a = 1"}"#)).unwrap();
    let What::Button { label, .. } = &view.content[0].what else {
        panic!()
    };
    assert_eq!(format!("{label:?}"), r#"Text([Plain("Add")])"#);
}

#[test]
fn calculations_are_understood() {
    for expression in [
        "a",
        "a+b*2-(a/b)%3",
        "a ** 2",
        "-a - -b",
        "!on && a > 1 || b <= 2",
        "on and not (a == 1) or a != 2",
        "a === 1 ? 'one' : a === 2 ? 'two' : 'more'",
        "word + ' ' + 'it\\\\'s'",
        "round(a, 2)",
        "round(a / b)",
        "Math.round(a * 100) / 100",
        "Math.max(a, b, 3)",
        "a.toFixed(2)",
        "word.length",
        "word.trim().toUpperCase()",
        "(a + b).toFixed(1)",
        "rows.length",
        "length(rows)",
        "count(rows)",
        "count(rows, item.done)",
        "count(rows, item.size > a && !item.done)",
        "sum(rows, item.size)",
        "sum(rows, item.size * 2, item.name == word)",
        "average(rows, item.size)",
        "min(rows, item.size)",
        "max(a, b)",
        "min(rows.length, 3)",
        "rows[0].name",
        "rows[count(rows) - 1].size + 1",
        "time(now)",
        "date(now)",
        "days('2030-01-31') - days(now)",
        "minutes(a)",
        "contains(word, 'x')",
        "number(word) + 1",
        "{a} * {b}",
        "twice / 2",
        "'{a} of {b}'",
        "null",
    ] {
        accepted(&shows(expression));
        accepted(&button(&format!("a = {expression}")));
    }
}

#[test]
fn statements_are_understood() {
    for statements in [
        "a = 1",
        "a = 1; b = 2;",
        "a += 2; a -= 1; a *= 3; a /= 2; a++; b--",
        "on = !on",
        "word = ''",
        "if (a > 1) { a = 0 }",
        "if (a > 1) { a = 0; } else if (on) { b = 1 } else { b = 2; } a = 3",
        "if (a > 1) return; a = 2",
        "if (on) a = 1; else a = 2;",
        "rows.push({name: word, size: a, done: false}); word = ''",
        "rows.push({'name': word})",
        "rows.remove(item.done)",
        "rows.remove(item.size > a)",
        "rows.clear(); others = []",
        "rows.setAll({done: true, size: item.size + 1})",
        "a = random(1, 6); b = random()",
        "a = Math.floor(Math.random() * 6) + 1",
    ] {
        accepted(&button(statements));
        accepted(&view("").replace(
            r#""content":[]"#,
            &format!(r#""every second":"{statements}","content":[{{"text":"x"}}]"#),
        ));
    }
    for statements in ["rows.remove(item)", "item.done = !item.done; item.size++"] {
        accepted(&view(&format!(
            r#"{{"list":"rows","content":[{{"button":"B","do":"{statements}"}}]}}"#
        )));
    }
}

#[test]
fn the_meaning_is_right() {
    let view = check(&button("if (on) { a += 1 }")).unwrap();
    let What::Button { press, .. } = &view.content[0].what else {
        panic!()
    };
    let one = Expression::Single(Single::Number(1.0));
    let sum = Expression::Two(
        crate::description::Operator::Plus,
        Box::new(Expression::Value(0)),
        Box::new(one),
    );
    assert_eq!(
        press,
        &[Statement::If {
            condition: Expression::Value(3),
            then: vec![Statement::Set(Target::Value(0), sum)],
            otherwise: vec![],
        }]
    );
    let Start::List(rows) = &view.values[4].start else {
        panic!()
    };
    assert_eq!((rows.fields.len(), rows.rows.len()), (3, 0));
    let Start::List(others) = &view.values[5].start else {
        panic!()
    };
    assert_eq!(others.rows, [[Single::Number(1.0)]]);
}

#[test]
fn a_condition_about_rows_chooses_them() {
    let list = |condition: &str| {
        let text = view(&format!(
            r#"{{"list":"rows","if":"{condition}","content":[{{"text":"x"}}]}}"#
        ));
        let element = check(&text).unwrap().content.remove(0);
        let What::List { filter, .. } = element.what else {
            panic!()
        };
        (filter.is_some(), element.condition.is_some())
    };
    assert_eq!(list("!item.done"), (true, false));
    assert_eq!(list("on"), (false, true));
    assert_eq!(list("count(rows, item.done) > 0"), (false, true));
}

#[test]
fn elements_can_create_values() {
    let text = r#"{"title":"T","values":{},"content":[
        {"input":"w","label":""},{"number":"n","label":""},{"switch":"s","label":""},
        {"choice":"c","label":"","options":["p","q"]},{"text":"{w}{n}{s}{c}"}]}"#;
    let view = check(text).unwrap();
    let starts: Vec<_> = view.values.into_iter().map(|value| value.start).collect();
    let expected = [
        Single::Text(String::new()),
        Single::Number(0.0),
        Single::Flag(false),
        Single::Text("p".into()),
    ];
    assert_eq!(starts, expected.map(Start::Single));
}

#[test]
fn names_can_be_written_in_another_way() {
    let text = r#"{"title":"T","values":{"some_value":1,"a":2,"A":3,"rows":[{"oneField":1}]},"content":[
        {"number":"Some Value","label":""},{"text":"{someValue + A}"},
        {"table":"rows","columns":{"F":"{item.one_field}"}}]}"#;
    let view = check(text).unwrap();
    assert_eq!(view.values.len(), 4);
    let expected = Expression::Two(
        Operator::Plus,
        Box::new(Expression::Value(0)),
        Box::new(Expression::Value(2)),
    );
    let What::Text(text) = &view.content[1].what else {
        panic!()
    };
    assert_eq!(text.0, [Piece::Calculated(expected)]);
}

#[test]
fn the_order_of_computed_values_does_not_matter() {
    let text = r#"{"title":"T","values":{"v":1},"computed":{"c":"b + a","b":"a","a":"v"},"content":[{"text":"{c}"}]}"#;
    assert_eq!(check(text).unwrap().order, [2, 1, 0]);
    let circle = r#"{"title":"T","values":{},"computed":{"a":"b","b":"c + 1","c":"a","d":"1"},"content":[{"text":"x"}]}"#;
    assert!(reason(circle).contains("need each other: a, b, c"));
    let itself = r#"{"title":"T","values":{},"computed":{"a":"a + 1"},"content":[{"text":"x"}]}"#;
    assert!(reason(itself).contains("need each other: a"));
}

#[test]
fn mistakes_are_named() {
    for (text, expected) in [
        ("", "one JSON object"),
        ("Sorry, no.", "one JSON object"),
        ("}{", "JSON is wrong"),
        (r#"{"title":"T""#, "one JSON object"),
        (r#"{"title":"T"}"#, "\"content\" has to be"),
        (r#"{"content":[]}"#, "\"title\" has to be"),
        (&view(""), "at least one element"),
        (
            r#"{"title":"T","script":"x","content":[]}"#,
            "no part \"script\"",
        ),
        (r#"{"title":"T","title":"T","content":[]}"#, "twice"),
        (&view(r#"{"image":"x"}"#), "no element with \"image\""),
        (
            &view(r#"{"type":"button","text":"x"}"#),
            "\"text\" has no \"type\"",
        ),
        (&view(r#"{"text":"x","button":"y"}"#), "two elements"),
        (&view(r#"{"text":"x","color":"red"}"#), "no \"color\""),
        (&view(r#"{"button":"x"}"#), "needs \"do\""),
        (&view(r#"{"button":"x","do":""}"#), "no statement"),
        (&view(r#"{"button":"","do":"a = 1"}"#), "text in words"),
        (&view(r#"{"button":"🎉","do":"a = 1"}"#), "text in words"),
        (
            &view(r#"{"text":"{c}"}"#),
            "no value `c`, the values are: a, b",
        ),
        (&view(r#"{"text":"{rows}"}"#), "is a list"),
        (&view(r#"{"text":"{a"}"#), "brace has no end"),
        (
            &view(r#"{"text":"{item.name}"}"#),
            "only exists for the rows",
        ),
        (&view(r#"{"text":"{random(1, 6)}"}"#), "only works in"),
        (&view(r#"{"list":"a","content":[]}"#), "`a` is not a list"),
        (
            &view(r#"{"list":"rows","content":[{"list":"rows","content":[]}]}"#),
            "another list",
        ),
        (
            &view(r#"{"list":"rows","content":[{"entries":"rows"}]}"#),
            "another list",
        ),
        (
            &view(r#"{"list":"rows","content":[{"timer":"a"}]}"#),
            "cannot stand in the rows",
        ),
        (&view(r#"{"entries":"a"}"#), "`a` is not a list"),
        (&view(r#"{"slides":"rows"}"#), "needs \"front\""),
        (
            &view(r#"{"timer":"a","seconds":1,"phases":{"One":1}}"#),
            "not both",
        ),
        (&view(r#"{"timer":"a","phases":{}}"#), "names and seconds"),
        (
            &view(r#"{"timer":"a","mode":"up","seconds":1}"#),
            "\"down\"",
        ),
        (&view(r#"{"timer":"a","mode":"down"}"#), "\"up\""),
        (&view(r#"{"timer":"a","phases":{"One":[]}}"#), "calculation"),
        (
            &view(r#"{"list":"rows","content":[{"text":"{item.x}"}]}"#),
            "no field `x`, the fields are: name",
        ),
        (
            &view(r#"{"input":"rows","label":"x"}"#),
            "not a single value",
        ),
        (&view(r#"{"input":"twice","label":"x"}"#), "is computed"),
        (
            &view(r#"{"input":"New York","label":"x"}"#),
            "no value `New`",
        ),
        (
            &view(r#"{"choice":"word","label":"x","options":[]}"#),
            "list of texts",
        ),
        (
            &view(r#"{"number":"a","label":"x","min":"low"}"#),
            "has to be a number",
        ),
        (&view(r#"{"alert":"x","look":"pink"}"#), "one of info, good"),
        (&button("twice = 1"), "is computed"),
        (&button("c = 1"), "no value `c`"),
        (&button("a = "), "expected a value at the end"),
        (&button("a 1"), "expected `=`"),
        (&button("a = 1 b = 2"), "expected `;`"),
        (&button("let c = 1"), "`let` does not exist"),
        (&button("rows.map(a)"), "`rows.map` does not exist"),
        (&button("rows.remove(item)"), "only works in the rows"),
        (&button("rows.push({x: 1})"), "no field `x`"),
        (&button("a = 'x' * 2"), "cannot calculate with a text"),
        (&button("a = 2 - 'x'"), "cannot calculate with a text"),
        (&button("a = eval(word)"), "no function `eval`"),
        (&button("a = if (on) { 1 }"), "CONDITION ? A : B"),
        (&button("a = round()"), "wrong number of arguments"),
        (&button("a = count(b)"), "needs a list first"),
        (&button("a = 1 @ 2"), "`@` does not belong"),
        (&button("a = 'x"), "quotes has no end"),
        (&button("while (on) { a = 1 }"), "no value `while`"),
        (
            r#"{"title":"T","values":{"now":1},"content":[{"text":"x"}]}"#,
            "another meaning",
        ),
        (
            r#"{"title":"T","values":{"a b":1},"content":[{"text":"x"}]}"#,
            "cannot be a name",
        ),
        (
            r#"{"title":"T","values":{"a":{}},"content":[{"text":"x"}]}"#,
            "`a` has to be",
        ),
        (
            r#"{"title":"T","values":{"a":[1]},"content":[{"text":"x"}]}"#,
            "named fields",
        ),
        (
            r#"{"title":"T","values":{"a":[]},"content":[{"text":"x"}]}"#,
            "names the fields",
        ),
    ] {
        let reason = reason(text);
        assert!(reason.contains(expected), "{text}\n{reason}");
    }
}

#[test]
fn everything_has_a_limit() {
    let many =
        |count: usize, one: fn(usize) -> String| (0..count).map(one).collect::<Vec<_>>().join(",");
    let text = |_| r#"{"text":"x"}"#.to_string();
    accepted(&view(&many(most::ELEMENTS, text)));
    reason(&view(&many(most::ELEMENTS + 1, text)));
    let values = |count| {
        let values = many(count, |at| format!(r#""v{at}":1"#));
        format!(r#"{{"title":"T","values":{{{values}}},"content":[{{"text":"x"}}]}}"#)
    };
    accepted(&values(most::VALUES));
    reason(&values(most::VALUES + 1));
    let nested = |depth: usize| {
        let text = r#"{"row":["#.repeat(depth) + r#"{"text":"x"}"# + &"]}".repeat(depth);
        view(&text)
    };
    accepted(&nested(most::DEPTH));
    reason(&nested(most::DEPTH + 1));
    reason(&nested(5000));
    reason(&shows(&("(".repeat(900) + "a" + &")".repeat(900))));
    reason(&shows(&("!".repeat(1900) + "a")));
    reason(&shows(&("-".repeat(1900) + "a")));
    reason(&shows(&("a+".repeat(900) + "a")));
    reason(&shows(&("a?".repeat(400) + "a" + &":a".repeat(400))));
    reason(&button(&"a=1;".repeat(100)));
    reason(&button(&("if(a){".repeat(100) + "a=1" + &"}".repeat(100))));
    reason(&button(&("if(a)".repeat(100) + "a=1")));
    reason(&shows(&format!("'{}'", "x".repeat(most::TEXT))));
    reason(&format!("{{{}}}", " ".repeat(most::DESCRIPTION)));
    reason(&shows(&format!("a + {}", "9".repeat(400))));
    reason(&view(&format!(
        r#"{{"text":"{}"}}"#,
        "ä".repeat(most::TEXT)
    )));
}

fn on_the_stack_of_a_cell(work: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().stack_size(256 << 10);
    thread.spawn(work).unwrap().join().unwrap();
}

#[test]
fn the_longest_calculations_fit_on_the_stack_of_a_cell() {
    on_the_stack_of_a_cell(|| {
        let quotes = |count: usize| {
            (0..count).fold("a".to_string(), |inside, _| {
                let inside = inside.replace('\\', "\\\\").replace('\'', "\\'");
                format!("'{{{inside}}}'")
            })
        };
        let sum = |count: usize| "1+".repeat(count - 1) + "1";
        accepted(&shows(&sum(most::STEPS_DEEP)));
        for expression in [
            sum(999),
            "a.trim()".to_string() + &".trim()".repeat(280),
            "a**".repeat(600) + "a",
            "not ".repeat(480) + "a",
            quotes(8),
            format!("{}{}{}", "(".repeat(23), sum(900), ")".repeat(23)),
            format!("{}a{}", "round(".repeat(23), "+1)".repeat(23)),
        ] {
            assert!(expression.len() < most::TEXT, "{}", expression.len());
            let expression = expression.replace('\\', "\\\\");
            let _ = check(&shows(&expression));
            let _ = check(&button(&format!("a = {expression}")));
        }
        assert!(reason(&shows(&sum(most::STEPS_DEEP + 1))).contains("too long"));
        assert!(reason(&shows(&sum(999))).contains("too long"));
    });
}

/// The expression of a view that shows it.
fn read(expression: &str) -> Expression {
    let text = view(&format!(
        r#"{{"list":"rows","content":[{{"text":"{{{expression}}}"}}]}}"#
    ))
    .replace(r#""a":1"#, r#""a":1,"size":5,"Name":"n""#);
    let mut view = check(&text).unwrap_or_else(|refused| {
        panic!(
            "{expression}
{refused:?}"
        )
    });
    let What::List { content, .. } = &mut view.content[0].what else {
        panic!()
    };
    let What::Text(text) = &mut content[0].what else {
        panic!()
    };
    match text.0.remove(0) {
        Piece::Calculated(expression) => expression,
        Piece::Plain(text) => panic!("{text}"),
    }
}

#[test]
fn list_functions_mean_the_field_of_the_same_name() {
    for (short, long) in [
        ("sum(rows, size)", "sum(rows, item.size)"),
        ("max(rows, size * 2)", "max(rows, item.size * 2)"),
        (
            "sum(rows, size, size > 3)",
            "sum(rows, item.size, item.size > 3)",
        ),
        (
            "count(rows, '{size}' == '1')",
            "count(rows, '{item.size}' == '1')",
        ),
        (
            "count(rows, name == word)",
            "count(rows, item.name == word)",
        ),
        ("sum(others, x)", "sum(others, item.x)"),
    ] {
        assert_eq!(read(short), read(long), "{short}");
    }
    let value = format!("{:?}", read("size"));
    for expression in [
        "count(rows) + size",
        "sum(others, size)",
        "sum(rows, 1) + size",
        // Whoever writes `item.` for the field means the value without it.
        "count(rows, item.name == 'x' && size > 1)",
        "count(rows, size > item.size)",
    ] {
        assert!(
            format!("{:?}", read(expression)).contains(&value),
            "{expression}"
        );
    }
    assert_eq!(
        check(&button("rows.remove(done)")),
        check(&button("rows.remove(item.done)"))
    );
    let with_value =
        |statement: &str| check(&button(statement).replace(r#""a":1"#, r#""a":1,"size":5"#));
    assert_eq!(
        with_value("rows.remove(size > 3)"),
        with_value("rows.remove(item.size > 3)")
    );
    assert_ne!(
        with_value("rows.push({size: size})"),
        with_value("rows.push({size: 0})")
    );
}

#[test]
fn the_word_not_is_about_the_whole_comparison() {
    for (words, signs) in [
        ("not a == b", "!(a == b)"),
        ("not a > b", "!(a > b)"),
        ("not a + 1 == b and on", "!(a + 1 == b) && on"),
        ("on or not a != b", "on || !(a != b)"),
        ("not not a == b", "!!(a == b)"),
        ("not on", "!on"),
        ("not (a == b) or on", "!(a == b) || on"),
        ("on == not on", "on == !on"),
    ] {
        assert_eq!(read(words), read(signs), "{words}");
    }
    assert_ne!(read("!a == b"), read("not a == b"));
    assert_eq!(read("!a == b"), read("(!a) == b"));
}

#[test]
fn a_view_without_anything_to_see_is_blank() {
    for (content, is_blank) in [
        (r#"{"big":""}"#, true),
        (
            r#"{"divider":true},{"row":[{"text":" "},{"note":""}]}"#,
            true,
        ),
        (r#"{"card":"","content":[{"text":""}]}"#, true),
        (r#"{"card":"C","content":[{"text":""}]}"#, false),
        (r#"{"big":"{word}"}"#, false),
        (r#"{"text":""},{"button":"B","do":"a = 1"}"#, false),
    ] {
        assert_eq!(
            check(&view(content)).unwrap().is_blank(),
            is_blank,
            "{content}"
        );
    }
}

#[test]
fn random_text_never_stops_the_checker() {
    let good = view(
        r#"{"list":"rows","if":"!item.done","content":[{"text":"{item.name}: {round(item.size, 2)}"},{"button":"B","do":"if (a > 1) { rows.remove(item) } else { word = 'ä' }"}]}"#,
    );
    let pieces = [
        "{", "}", "[", "]", "\"", "'", "(", ")", ",", ":", ";", ".", "a", "rows", "item", "if",
        "1", "\\", " ", "ä", "=", "+", "?", "null", "count(", "🎉",
    ];
    let mut random = crate::tests::Random(7);
    for _ in 0..30_000 {
        let mut text = good.clone();
        for _ in 0..=random.below(3) {
            let mut at = random.below(text.len());
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            match random.below(3) {
                0 => text.insert_str(at, pieces[random.below(pieces.len())]),
                1 => {
                    text.remove(at);
                }
                _ => {
                    text.remove(at);
                    text.insert_str(at, pieces[random.below(pieces.len())]);
                }
            }
        }
        let _ = check(&text);
    }
}

pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit
    }
}

#[test]
fn a_view_has_a_symbol_for_the_menu() {
    let icon = |icon: &str| {
        let text = format!(r#"{{"title":"T 🎲","icon":{icon},"content":[{{"text":"x 🎲"}}]}}"#);
        let description = check(&text).unwrap();
        assert_eq!(description.title, "T");
        description.icon
    };
    assert_eq!(icon(r#"" 🎲""#), "🎲");
    assert_eq!(icon("5"), "");
}
