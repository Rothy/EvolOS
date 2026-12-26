use super::*;

const TASKS: &str = include_str!("../../examples/tasks.txt");
const SOLITAIRE: &str = include_str!("../../examples/solitaire.txt");
const BUDGET: &str = include_str!("../../examples/budget.txt");

fn problems(answer: &str) -> Vec<String> {
    let problems = check(&Parts::read(answer).unwrap()).err();
    let problems = problems.unwrap_or_default();
    problems
        .iter()
        .map(|problem| format!("{problem}"))
        .collect()
}

/// The problems of a view with this content.
fn of_content(content: &str) -> Vec<String> {
    problems(&format!(
        r#"=== view
{{"title": "Test", "values": {{"a": 1, "list": [1, 2]}}, "content": [
{content}
]}}
=== element tile
{{"takes": ["name", "color"], "size": [10, 10], "content": [{{"rect": [0, 0, 10, 10], "fill": "color"}}]}}
=== processes
// Adds one.
function add() {{ a++; }}"#
    ))
}

#[track_caller]
fn says(content: &str, expected: &[&str]) {
    let problems = of_content(content);
    for part in expected {
        let is_there = problems.iter().any(|problem| problem.contains(part));
        assert!(is_there, "{part} is missing in {problems:#?}");
    }
    assert_eq!(problems.is_empty(), expected.is_empty(), "{problems:#?}");
}

#[test]
fn real_answers_open() {
    for example in [TASKS, SOLITAIRE, BUDGET] {
        let checked = check(&Parts::read(example).unwrap());
        let checked = checked.unwrap_or_else(|problems| panic!("{problems:#?}"));
        assert_eq!(checked.elements().len(), 1);
        assert!(check(checked.parts()).is_ok(), "also after the correction");
    }
}

#[test]
fn good_content_has_no_problems() {
    says(r#"{"text": "{a} and {list.length}"}"#, &[]);
    says(r#"{"button": "More", "do": "add()"}"#, &[]);
    says(
        r#"{"each": "list", "as": "one", "index": "i", "content": [{"text": "{one + i}"}]}"#,
        &[],
    );
    says(
        r#"{"board": [100, 100], "content": [{"rect": [0, "a", 1, 1], "press": "a = 2"}]}"#,
        &[],
    );
    says(
        r#"{"element": "tile", "with": {"name": "'x'", "color": "'red'"}}"#,
        &[],
    );
    says(
        r#"{"board": [9, 9], "content": [{"rect": [0, 0, 1, 1], "key": "the-top"}]}"#,
        &[],
    );
}

#[test]
fn unknown_names_are_found_with_their_line() {
    says(r#"{"text": "{b}"}"#, &["view, line 2:", "`b`"]);
    says(r#"{"button": "More", "do": "ad()"}"#, &["`ad`"]);
    says(
        r#"{"button": "More", "do": "setTimeout(add, 5)"}"#,
        &["`setTimeout`", "every"],
    );
    says(
        r#"{"button": "More", "do": "window.close()"}"#,
        &["`window`"],
    );
    says(
        r#"{"each": "list", "content": [{"text": "{i}"}]}"#,
        &["`i`"],
    );
    let text = "=== view\n{\"title\": \"A\", \"content\": []}\n=== processes\n\nfunction f() {\n  return g();\n}";
    let problems = problems(text);
    assert!(problems[0].contains("`g`"), "{problems:?}");
    assert!(problems[0].starts_with("processes, line 1"), "{problems:?}");
}

#[test]
fn unreadable_processes_are_the_only_problem() {
    let answer = "=== view
{\"title\": \"A\", \"content\": [{\"text\": \"{total()}\"}]}
                  === processes
function total() { return 1 +; }";
    let problems = problems(answer);
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].contains("processes, line 1"), "{problems:#?}");
}

#[test]
fn unknown_elements_parameters_and_things_are_found() {
    says(r#"{"element": "tyle"}"#, &["element tyle`", "tile"]);
    says(r#"{"element": "tile", "with": {"nam": 1}}"#, &["`nam`"]);
    says(r#"{"headline": "A"}"#, &["headline"]);
    says(
        r#"{"board": [100, 100], "content": [{"box": [0, 0, 1, 1]}]}"#,
        &["box"],
    );
    says(
        r#"{"board": [100, 100], "content": [{"rect": [0, 0, 1]}]}"#,
        &["[0,0,1]"],
    );
    says(
        r#"{"board": [100, 100], "content": [{"rect": [0, 0, 1, 1], "fill": "gren"}]}"#,
        &["gren"],
    );
}

#[test]
fn broken_code_is_shown() {
    says(r#"{"text": "{a +}"}"#, &["a +"]);
    says(r#"{"button": "A", "do": "a = = 1"}"#, &["a = = 1"]);
    says(r#"{"text": "A" "B"}"#, &["JSON", "line 2"]);
}

#[test]
fn an_ability_must_be_declared_and_known() {
    let view = "=== view\n{\"title\": \"A\", \"content\": [{\"text\": \"{time.now().hour}\"}]}\n";
    assert!(problems(&format!("{view}=== abilities\n[\"time\"]")).is_empty());
    assert!(problems(view)[0].contains("`time`"));
    let unknown = problems(&format!("{view}=== abilities\n[\"time\", \"web\"]"));
    assert_eq!(
        unknown,
        ["abilities: There is no ability `web`. There are: time."]
    );
}

#[test]
fn an_element_cannot_contain_itself() {
    let answer = |inner: &str| {
        format!(
            "=== view\n{{\"title\": \"A\", \"content\": [{{\"element\": \"a\"}}]}}\n\
             === element a\n{{\"size\": [9, 9], \"content\": [{{\"element\": \"b\", \"at\": [0, 0]}}]}}\n\
             === element b\n{{\"size\": [9, 9], \"content\": [{inner}]}}"
        )
    };
    assert!(
        problems(&answer("")).is_empty(),
        "{:?}",
        problems(&answer(""))
    );
    let circle = problems(&answer("{\"element\": \"a\", \"at\": [0, 0]}"));
    assert!(circle[0].contains("contains itself"), "{circle:?}");
}

#[test]
fn a_name_means_one_thing() {
    let answer = "=== view\n{\"title\": \"A\", \"values\": {\"add\": 1, \"my value\": 2}, \"content\": []}\n\
                  === processes\nfunction add() {}";
    let problems = problems(answer);
    assert!(problems.iter().any(|problem| problem.contains("`add`")));
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("`my value`"))
    );
}

#[test]
fn unknown_properties_are_only_named_beside_real_problems() {
    says(r#"{"text": "A", "colour": "red"}"#, &[]);
    says(r#"{"text": "{b}", "colour": "red"}"#, &["`b`", "colour"]);
}

#[test]
fn there_are_limits() {
    let long = format!(
        "=== view\n{{\"title\": \"{}\", \"content\": []}}",
        "a".repeat(LONGEST)
    );
    assert!(problems(&long)[0].contains("too long"));
    let deep = format!("{}{}", r#"{"row": ["#.repeat(200), "]}".repeat(200));
    assert!(!of_content(&deep).is_empty());
    let many = r#"{"divider": true},"#.repeat(3_100);
    assert!(!of_content(many.trim_end_matches(',')).is_empty());
}

/// Whatever a model writes, the answer is a list of problems at worst.
#[test]
fn broken_parts_never_panic() {
    for example in [TASKS, SOLITAIRE, BUDGET] {
        let letters: Vec<char> = example.chars().collect();
        let mut random = 7_u64;
        for _ in 0..150 {
            let mut letters = letters.clone();
            for _ in 0..3 {
                random = random
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                let place = (random >> 33) as usize % letters.len();
                match random >> 62 {
                    0 => drop(letters.remove(place)),
                    1 => letters.insert(place, '"'),
                    2 => letters.truncate(place.max(1)),
                    _ => letters[place] = '{',
                }
            }
            let answer: String = letters.into_iter().collect();
            if let Ok(parts) = Parts::read(&answer) {
                let _ = check(&parts);
                crate::list(&parts);
            }
            crate::begun(&answer);
        }
    }
}

#[test]
fn slips_that_are_clear_are_corrected() {
    says(
        r#"{"board": [99, 99], "content": [
            {"each": "list", "index": "i", "content": [
                {"text": "{item", "at": [8, 70 + i*8]}, {"rect": [i * 2, 0, 9, 9], "text": "A", "at": [1, 1]}]}]}"#,
        &[],
    );
    says(
        r#"{"note": "A.\", \"table\": \"list\", \"as\": \"one\", \"columns\": {\"Name\": \"{one}\"}}"#,
        &[],
    );
    says(
        r#"{"board": [99, 99], "content": [{"rect": [0, 0, 9, 9], "text": "A"}]}"#,
        &["`rect` does not know `text`"],
    );
    says(r#"{"text": "{a +"}"#, &["A `}` is missing"]);
}

#[test]
fn a_forgotten_bracket_is_added_or_named() {
    let with = |processes: &str| {
        problems(&format!(
            "=== view\n{{\"title\": \"T\", \"content\": [\"{{a()}}\"]}}\n=== processes\n{processes}"
        ))
    };
    let clear = "function a() {\n  if (b()) {\n    return 1;\n  return 2;\n}\n\nfunction b() {\n  return 0;\n}";
    assert_eq!(with(clear), [""; 0]);
    let unclear = "function a() {\n  if (b()) {\n    return 1;\n}\n\nfunction b() {\n  return 0;\n";
    assert!(with(unclear)[0].contains("processes, line 2: This `{` is never closed"));
}

#[test]
fn a_title_has_no_calculations() {
    for (text, title) in [
        ("Week – {done()} of {a.b} {`}`}", "Week"),
        ("{a} points", "points"),
        ("Tasks (home)", "Tasks (home)"),
    ] {
        let answer = format!("=== view\n{{\"title\": \"{text}\", \"content\": []}}");
        let checked = check(&Parts::read(&answer).unwrap()).unwrap();
        assert_eq!(checked.title(), title);
        assert_eq!(crate::begun(&answer).title.unwrap(), title);
    }
}
