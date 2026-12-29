use alloc::{format, string::String};
use evolos_view_parts::{Parts, check};

use super::*;

fn checked(view: &str, processes: &str) -> Checked {
    let mut text = format!("=== view\n{view}\n");
    if !processes.is_empty() {
        text.push_str(&format!("=== processes\n{processes}\n"));
    }
    let checked = check(&Parts::read(&text).unwrap());
    checked.unwrap_or_else(|problems| panic!("{problems:#?}"))
}

fn live(view: &str, processes: &str) -> Live {
    Live::new(checked(view, processes), 100.0, 1)
}

fn ids(live: &mut Live) -> Vec<Id> {
    let mut ids = Vec::new();
    walk(&live.nodes(), &mut |node| ids.push(node.id));
    ids
}

fn texts(live: &mut Live) -> Vec<String> {
    let mut texts = Vec::new();
    walk(&live.nodes(), &mut |node| {
        if let Shown::Text(text) = &node.what {
            texts.push(text.clone());
        }
    });
    texts
}

#[test]
fn a_fault_leaves_the_values_as_they_were() {
    let mut live = live(
        r#"{"title": "T", "values": {"a": 1, "list": []}, "content": [
            {"button": "Bad", "do": "bad()"}, {"button": "Good", "do": "a++"}, {"text": "{a}"}]}"#,
        "// Fails in the middle.\nfunction bad() {\n  a = 5;\n  list[0].name = 1;\n}",
    );
    let ids = ids(&mut live);
    live.handle(&Event::Press(ids[0]));
    let problem = live.problem().expect("it failed").clone();
    assert_eq!(
        (problem.part.as_str(), problem.line),
        ("processes", Some(4))
    );
    assert_eq!(texts(&mut live), ["1"]);
    live.handle(&Event::Press(ids[1]));
    assert!(live.problem().is_none(), "it works again");
    assert_eq!(texts(&mut live), ["2"]);
}

#[test]
fn a_view_that_never_ends_is_stopped() {
    let mut live = live(
        r#"{"title": "T", "values": {"a": 1}, "content": [{"button": "B", "do": "run()"}]}"#,
        "// Never ends.\nfunction run() { while (true) a++; }",
    );
    let id = ids(&mut live)[0];
    live.handle(&Event::Press(id));
    assert!(live.problem().is_some());
    assert_eq!(live.values(), r#"{"a":1}"#);
}

#[test]
fn beats_run_as_often_as_they_are_due() {
    let mut live = live(
        r#"{"title": "T", "values": {"a": 0, "on": true},
            "every": [{"seconds": 0.25, "if": "on", "do": "a++"}],
            "content": [{"text": "{a}"}, {"button": "B", "do": "on = !on"}]}"#,
        "",
    );
    live.tick(100.0);
    assert_eq!(live.rest(), Some(0.25));
    live.tick(100.125);
    assert_eq!(texts(&mut live), ["0"]);
    live.tick(100.5);
    assert_eq!(texts(&mut live), ["2"], "none is lost");
    let button = ids(&mut live)[1];
    live.handle(&Event::Press(button));
    assert_eq!(live.rest(), None);
    live.tick(110.0);
    assert_eq!(texts(&mut live), ["2"]);
    live.handle(&Event::Press(button));
    live.tick(110.0);
    live.tick(110.25);
    assert_eq!(texts(&mut live), ["3"]);
}

#[test]
fn a_changed_look_keeps_the_values() {
    let view = |title: &str, step: u32| {
        format!(
            r#"{{"title": "{title}", "values": {{"a": 0, "step": {step}}}, "content": [
                {{"button": "B", "do": "a += step"}}, {{"text": "{{a}}"}}]}}"#
        )
    };
    let mut live = live(&view("One", 1), "");
    let button = ids(&mut live)[0];
    live.handle(&Event::Press(button));
    let mut live = live.changed(checked(&view("Two", 10), ""));
    assert_eq!(live.title(), "Two");
    assert_eq!(texts(&mut live), ["1"]);
    live.handle(&Event::Press(button));
    assert_eq!(texts(&mut live), ["11"], "a changed value is new");
}

#[test]
fn the_trial_finds_what_only_happens_in_use() {
    const FAILS: &str = "// Fails.\nfunction fail(a) { return a.b.c; }";
    let tried = |content: &str| {
        let view =
            format!(r#"{{"title": "T", "values": {{"on": false}}, "content": [{content}]}}"#);
        Live::trial(&checked(&view, FAILS))
    };
    for content in [
        r#"{"button": "B", "do": "fail({})"}"#,
        r#"{"checkbox": "on", "label": "L", "do": "fail({})"}"#,
        r#"{"board": [100, 100], "content": [
            {"rect": [0, 0, 20, 20], "fill": "red", "drag": "1"},
            {"rect": [50, 0, 20, 20], "fill": "red", "drop": "fail(dropped)"}]}"#,
        r#"{"tabs": [{"tab": "A", "content": []}, {"tab": "B", "content": [{"text": "{fail({})}"}]}]}"#,
    ] {
        let problems = tried(content).expect_err(content);
        assert_eq!(problems[0].part, "processes", "{problems:?}");
    }
    assert_eq!(tried(r#"{"switch": "on", "label": "L"}"#), Ok(()));
}

#[test]
fn a_picture_that_takes_too_long_is_not_drawn() {
    let shapes = |count: u32, side: u32| {
        format!(
            r##"{{"title": "T", "content": [{{"board": [1000, 700], "content": [
                {{"each": "{count}", "as": "at", "content": [
                    {{"rect": [0, 0, {side}, {side}], "radius": 20, "fill": "#123456",
                      "shadow": true}}]}}]}}]}}"##
        )
    };
    let much = shapes(1000, 600);
    let problems = Live::trial(&checked(&much, "")).expect_err("it takes too long");
    assert!(problems[0].text.contains("too long"), "{problems:?}");
    let mut live = live(&much, "");
    live.nodes();
    assert!(live.problem().is_some());
    assert_eq!(Live::trial(&checked(&shapes(1000, 30), "")), Ok(()));
}

#[test]
fn large_values_are_compared_without_writing_them() {
    let mut live = live(
        r#"{"title": "T", "values": {"list": [], "at": 0}, "content": [
            {"button": "Fill", "do": "fill()"},
            {"board": [300, 100], "content": [
                {"rect": [0, 0, 20, 20], "fill": "red", "drag": "1"},
                {"rect": [50, 0, 20, 20], "fill": "red", "drop": "at = 1"},
                {"rect": [100, 0, 20, 20], "fill": "red", "drop": "at = 1"},
                {"rect": [150, 0, 20, 20], "fill": "red", "drop": "at = 2"},
                {"rect": [200, 0, 20, 20], "fill": "red", "drop": "at = 0"}]}]}"#,
        "// One text, often.
function fill() {
  const text = 'x'.repeat(1000000);
  for (let i = 0; i < 2000; i++) list.push(text);
}",
    );
    let button = ids(&mut live)[0];
    live.handle(&Event::Press(button));
    assert_eq!(live.problem(), None);
    let dragged = {
        let mut dragged = None;
        walk(&live.nodes(), &mut |node| {
            if let Shown::Board(board) = &node.what {
                dragged = board
                    .things
                    .iter()
                    .find(|thing| thing.is_draggable)
                    .map(|thing| thing.id);
            }
        });
        dragged.expect("it can be dragged")
    };
    assert_eq!(live.offers(dragged).len(), 2, "each result once");
}

#[test]
fn columns_also_work_the_other_way_around() {
    let mut live = live(
        r#"{"title": "T", "values": {"people": [{"name": "Ada", "age": 36}, {"name": "Bo"}], "pairs": [[1, "a"]]}, "content": [
            {"table": "people", "columns": {"Name": "{item.name}!", "Age": "item.age", "Note": "none"}},
            {"table": "people", "columns": {"name": "First name", "age": "Age"}},
            {"table": "pairs", "columns": {"0": "Number", "1": "Letter"}}]}"#,
        "",
    );
    let mut tables = Vec::new();
    walk(&live.nodes(), &mut |node| {
        if let Shown::Table { titles, rows, .. } = &node.what {
            let rows: Vec<String> = rows.iter().map(|cells| cells.join("|")).collect();
            tables.push(format!("{}: {}", titles.join("|"), rows.join(", ")));
        }
    });
    let expected = [
        "Name|Age|Note: Ada!|36|none, Bo!||none",
        "First name|Age: Ada|36, Bo|",
        "Number|Letter: 1|a",
    ];
    assert_eq!(tables, expected);
}

#[test]
fn the_trial_waits_for_an_answer_after_matching_presses() {
    let view = r##"{"title": "T",
        "values": {"turn": 0, "from": -1},
        "every": {"seconds": 0.5, "do": "if (turn === 1) answer()"},
        "content": [{"board": [80, 80], "content": [
            {"each": "64", "as": "at", "content": [
                {"rect": ["10 * (at % 8)", "10 * Math.floor(at / 8)", 10, 10],
                 "fill": "{at === from ? 'yellow' : 'gray'}", "press": "take(at)"},
                {"circle": ["10 * (at % 8) + 5", "10 * Math.floor(at / 8) + 5", 2],
                 "fill": "red", "if": "from >= 0 && at === from - 16", "press": "take(at)"}]}]}]}"##;
    let processes = "// Chooses a piece, then its place.\nfunction take(at) {\n  \
        if (at >= 48) { from = at; return; }\n  \
        if (from >= 0 && at === from - 16) { from = -1; turn = 1; }\n}\n\
        // Answers.\nfunction answer() {\n  let best = null;\n  turn = best.to;\n}";
    let problems = Live::trial(&checked(view, processes)).expect_err("the answer fails");
    assert!(problems[0].text.contains("best"), "{problems:?}");
}

#[test]
fn symbols_without_a_picture_are_named() {
    let view = r#"{"title": "T", "content": [{"text": "🔴 ⭐ ❤️"},
        {"text": "🧿"}]}"#;
    let processes = "// 🧿 is fine here.\nfunction name() { return '🧿'; }";
    let problems = Live::trial(&checked(view, processes)).expect_err("nobody sees it");
    let places: Vec<_> = problems.iter().map(|one| (&*one.part, one.line)).collect();
    assert_eq!(places, [("view", Some(2)), ("processes", Some(2))]);
    assert!(problems[0].text.contains('🧿'));
}

#[test]
fn long_words_stay_in_their_card() {
    let view = |more: &str| {
        format!(
            r##"{{"title": "T", "values": {{"task": "Donaudampfschifffahrt with everybody"}},
                "content": [{{"board": [300, 200], "background": "#000000", "content": [
                    {{"text": "{{task}}", "at": [10, 20], "size": 20, "color": "#FFFFFF"{more}}}]}}]}}"##
        )
    };
    let bounds = |more: &str| {
        let mut live = live(&view(more), "");
        let mut bounds = None;
        walk(&live.nodes(), &mut |node| {
            if let Shown::Board(board) = &node.what {
                bounds = Some(board.pieces[0].bounds);
            }
        });
        bounds.expect("there is a text")
    };
    assert!(bounds("").right > 200.0);
    let (wrapped, cut) = (
        bounds(r#", "width": 100"#),
        bounds(r#", "width": 100, "lines": 1"#),
    );
    assert!(
        wrapped.right <= 110.0 && wrapped.bottom > 60.0,
        "{wrapped:?}"
    );
    assert!(cut.right <= 110.0 && cut.bottom <= 30.0, "{cut:?}");
}

/// EvolOS ends a chat that is silent for a minute, and a slow PC needs longer than
/// that for some views.
#[test]
fn the_trial_gives_a_sign_before_each_step() {
    let processes = "// Counts.\nfunction count(to) { for (let i = 0; i < to; i++) sum += 1; }";
    let signs = |count: u32| {
        let view = format!(
            r#"{{"title": "T", "values": {{"sum": 0}}, "content": [
                {{"button": "B", "do": "count({count})"}}]}}"#
        );
        let signs = core::cell::Cell::new(0);
        let count = || signs.set(signs.get() + 1);
        assert_eq!(
            Live::trial_while(&checked(&view, processes), &count),
            Ok(())
        );
        signs.get()
    };
    assert!(signs(1) > 100);
    // It gets tired, but not without a word.
    assert!((10..100).contains(&signs(300_000)), "{}", signs(300_000));
}

#[test]
fn the_trial_wants_a_reserve() {
    let view = |count: u32| {
        format!(
            r#"{{"title": "T", "values": {{"sum": 0}}, "content": [
                {{"button": "B", "do": "count({count})"}}]}}"#
        )
    };
    let processes = "// Counts.\nfunction count(to) { for (let i = 0; i < to; i++) sum += 1; }";
    let works = |count: &u32| {
        let mut live = live(&view(*count), processes);
        let button = ids(&mut live)[0];
        live.handle(&Event::Press(button));
        live.problem().is_none()
    };
    let counts = (0..32).map(|power| 1 << power);
    let most = counts.take_while(works).last().expect("a little works");
    assert!(Live::trial(&checked(&view(most), processes)).is_err());
    assert_eq!(Live::trial(&checked(&view(most / 4), processes)), Ok(()));
}
