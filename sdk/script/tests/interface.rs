//! What whoever runs programs relies on: parts, names, problems, faults,
//! writing, snapshots and abilities.

use evolos_script::{
    Budget, EVENT_STEPS, Expression, Fault, Host, Kind, Machine, NoAbilities, Problem, Program,
    Statements, Value, instead_of, is_built_in, json,
};

const PROGRAM: &str = r#"
// How many cards there are.
const COUNT = 52;

/* Unrelated. */

/**
 * Deals so many cards.
 * Stops at the end.
 */
function deal(n, { up = true, ...more } = {}, ...rest) {
  for (let i = 0; i < n; i++) stock.push(i % COUNT);
  helper(n);
} // On the line of deal.
const helper = (a, b = [1, 2]) => time.now(a) + b.length;
const [first, second] = [1, 2];
"#;

fn machine(source: &str, values: &str) -> Machine {
    let program = Program::read(source).unwrap_or_else(|problem| panic!("{problem:?}"));
    let values = json::read(values).unwrap().value();
    let values = values.as_object().unwrap().entries();
    let mut budget = Budget::new(EVENT_STEPS);
    Machine::new(&program, values, Box::new(NoAbilities(1)), &mut budget).unwrap()
}

fn tries(machine: &mut Machine, text: &str) -> Result<Value, Fault> {
    let what = Expression::read(text, &[]).unwrap_or_else(|problem| panic!("{problem:?}"));
    machine.value(&what, &[], &mut Budget::new(EVENT_STEPS))
}

fn text(machine: &mut Machine, text: &str) -> String {
    json::Json::of(&tries(machine, text).unwrap()).write(false)
}

fn run(machine: &mut Machine, text: &str) -> Result<(), Fault> {
    let what = Statements::read(text, &[]).unwrap_or_else(|problem| panic!("{problem:?}"));
    machine.run(&what, &[], &mut Budget::new(EVENT_STEPS))
}

#[test]
fn a_program_knows_its_parts() {
    let program = Program::read(PROGRAM).unwrap();
    let parts = program.parts();
    let names: Vec<&str> = parts.iter().map(|part| &*part.name).collect();
    assert_eq!(names, ["COUNT", "deal", "helper", "first", "second"]);
    assert_eq!(program.names(), ["stock", "time"]);

    assert_eq!(parts[0].kind, Kind::Constant);
    assert_eq!(parts[0].comment, "How many cards there are.");
    assert_eq!(parts[0].text, "const COUNT = 52;");
    assert_eq!(parts[0].line, 3);

    assert_eq!(parts[1].kind, Kind::Function);
    assert_eq!(parts[1].comment, "Deals so many cards.\nStops at the end.");
    assert_eq!(
        parts[1].parameters,
        ["n", "{ up = true, ...more } = {}", "...rest"]
    );
    assert_eq!(parts[1].names, ["stock", "COUNT", "helper"]);
    assert_eq!(parts[1].line, 11);
    assert!(parts[1].text.starts_with("function deal(n"));
    assert!(parts[1].text.ends_with("helper(n);\n}"));

    assert_eq!(parts[2].kind, Kind::Function);
    assert_eq!(parts[2].comment, "");
    assert_eq!(parts[2].parameters, ["a", "b = [1, 2]"]);
    assert_eq!(parts[2].names, ["time"]);
}

#[test]
fn calculations_know_their_names_and_places() {
    let read = |text: &str| Expression::read(text, &["task"]).unwrap();
    let what = read("task.done && list.filter(x => x > least).length + Math.max(1, list[0])");
    assert_eq!(what.names(), ["list", "least"]);
    for place in ["name", "task.done", "list[0].a", "task[name]"] {
        assert!(read(place).is_place(), "{place}");
    }
    for no_place in ["1", "a + b", "f()", "a?.b", "[a]", "Math"] {
        assert!(!read(no_place).is_place(), "{no_place}");
    }
    let what = Statements::read("let a = 1; b = a; f(n)", &["n"]).unwrap();
    assert_eq!(what.names(), ["b", "f"]);
}

#[test]
fn problems_say_where_and_what_instead() {
    let problem = |text: &str| Program::read(text).unwrap_err();
    let place = |text: &str| {
        let Problem { line, column, .. } = problem(text);
        (line, column)
    };
    assert_eq!(place("let a = 1;\nlet b = ;"), (2, 9));
    assert_eq!(place("let a = 'ä' + ♠;"), (1, 15));
    assert_eq!(place("a = 1;\r\n  class A {}"), (2, 3));
    for (text, part) in [
        ("class A {}", "Classes"),
        ("async function f() {}", "async"),
        ("this.a = 1", "this"),
        ("a.replace(/x/g, '')", "egular expression"),
        ("new Date()", "time.now()"),
        ("const a = 1; a = 2", "a"),
        ("let a; let a;", "a"),
        ("function f() { return 1", "}"),
        ("import a from 'b'", "import"),
    ] {
        let problem = problem(text);
        assert!(problem.text.contains(part), "{text}: {problem:?}");
        assert!(problem.text.len() < 200, "{problem:?}");
    }
    let program = Program::read("setTimeout(() => document.title = 1)").unwrap();
    assert_eq!(program.names(), ["setTimeout", "document"]);
    assert!(instead_of("setTimeout").unwrap().contains("every"));
    assert!(instead_of("deal").is_none());
    assert!(is_built_in("Math") && is_built_in("undefined") && !is_built_in("time"));
}

#[test]
fn faults_say_where_and_why() {
    let source = "function rankOf(card) {\n  return card.rank;\n}\nfunction all() { return [1].map(() => rankOf(list[5])); }";
    let mut machine = machine(source, r#"{"list": [], "text": "a"}"#);
    let fault = tries(&mut machine, "all()").unwrap_err();
    assert_eq!((&*fault.function, fault.line), ("rankOf", 2));
    assert!(fault.text.contains("Cannot read rank of"), "{fault:?}");
    assert!(!fault.limit);
    for (text, part) in [
        ("deal()", "deal is not defined"),
        ("list()", "list is not a function"),
        ("list.first()", "first"),
        ("list[0].rank", "Cannot read rank of"),
        ("null.a", "Cannot read a of null"),
        ("[...5]", "a list is needed"),
    ] {
        let fault = tries(&mut machine, text).unwrap_err();
        assert!(fault.text.contains(part), "{text}: {fault:?}");
    }
    let fault = run(&mut machine, "list = [];\nthrow new Error('Mine')").unwrap_err();
    assert_eq!((fault.line, &*fault.text), (2, "Mine"));
}

#[test]
fn runs_get_locals_and_write_to_places() {
    let mut machine = machine("", r#"{"tasks": [{"done": false}], "name": "a"}"#);
    let mut budget = Budget::new(EVENT_STEPS);
    let task = tries(&mut machine, "tasks[0]").unwrap();
    let done = Expression::read("task.done", &["i", "task"]).unwrap();
    let locals = [Value::Number(0.0), task];
    machine
        .set(&done, &locals, Value::Flag(true), &mut budget)
        .unwrap();
    assert_eq!(text(&mut machine, "tasks"), r#"[{"done":true}]"#);
    let name = Expression::read("name", &[]).unwrap();
    let list = Value::new_list(vec![Value::new_text("b")]);
    machine.set(&name, &[], list, &mut budget).unwrap();
    assert_eq!(text(&mut machine, "name"), r#"["b"]"#);
    let sum = Expression::read("1 + 2", &[]).unwrap();
    assert!(machine.set(&sum, &[], Value::Null, &mut budget).is_err());

    let row = Expression::read("i * 2 + row.at", &["i", "row", "i"]).unwrap();
    let place = Value::new_object(vec![("at".into(), Value::Number(5.0))]);
    let locals = [Value::Number(1.0), place, Value::Number(10.0)];
    let value = machine.value(&row, &locals, &mut budget).unwrap();
    assert_eq!(value.as_number(), Some(25.0));

    let before = budget.steps;
    machine.value(&row, &locals, &mut budget).unwrap();
    assert!((1..20).contains(&(before - budget.steps)));
}

#[test]
fn one_snapshot_brings_everything_back() {
    let source = "let moves = 0; const seen = new Set(); const box = { list: [] };";
    let mut machine = machine(source, r#"{"a": [1, {"b": 2}], "c": null}"#);
    run(&mut machine, "c = a[1]; seen.add(1)").unwrap();
    let begin = machine.snapshot();
    assert!(!machine.changed(&begin));
    run(&mut machine, "a[1].b = 3").unwrap();
    assert!(machine.changed(&begin));
    run(
        &mut machine,
        "a.push(4); moves++; seen.add(2); box.list.push(1)",
    )
    .unwrap();
    let later = machine.snapshot();
    machine.restore(&begin);
    let all = "[a, c, moves, [...seen], box]";
    let first = r#"[[1,{"b":2}],{"b":2},0,[1],{"list":[]}]"#;
    assert_eq!(text(&mut machine, all), first);
    assert!(!machine.changed(&begin));
    // Still the same object in both places.
    run(&mut machine, "c.b = 9").unwrap();
    assert_eq!(text(&mut machine, "a[1].b"), "9");
    machine.restore(&later);
    let second = r#"[[1,{"b":3},4],{"b":3},1,[1,2],{"list":[1]}]"#;
    assert_eq!(text(&mut machine, all), second);
    machine.restore(&begin);
    assert_eq!(text(&mut machine, all), first);
}

#[test]
fn values_and_parts_cannot_have_the_same_name() {
    let program = Program::read("function deal() {}\nlet n = 1;").unwrap();
    let begin = |name: &str| {
        let values = vec![(name.to_string(), Value::Number(5.0))];
        let host = Box::new(NoAbilities(1));
        Machine::new(&program, values, host, &mut Budget::new(EVENT_STEPS)).map(|_| ())
    };
    let fault = begin("deal").unwrap_err();
    assert!(fault.text.contains("deal"), "{fault:?}");
    assert!(begin("Math").is_err());
    assert!(begin("other").is_ok());
}

#[derive(Default)]
struct Weather {
    calls: Vec<String>,
    is_strict: bool,
}

impl Host for Weather {
    fn abilities(&self) -> &[&str] {
        &["weather"]
    }

    fn call(&mut self, ability: &str, name: &str, arguments: &[Value]) -> Result<Value, String> {
        self.calls.push(format!("{ability}.{name}"));
        if name != "at" {
            return Err(format!("weather has no {name}."));
        }
        let place = arguments[0].clone();
        let calls = Value::Number(self.calls.len() as f64);
        Ok(Value::new_object(vec![
            ("place".into(), place),
            ("calls".into(), calls),
        ]))
    }

    fn seed(&mut self) -> u64 {
        3
    }

    fn is_strict(&self) -> bool {
        self.is_strict
    }
}

#[test]
fn abilities_answer_and_can_fail() {
    let program = Program::read("function look(place) { return weather.at(place); }").unwrap();
    let mut budget = Budget::new(EVENT_STEPS);
    let host = Box::new(Weather::default());
    let mut machine = Machine::new(&program, Vec::new(), host, &mut budget).unwrap();
    assert_eq!(
        text(&mut machine, "look('Bern')"),
        r#"{"place":"Bern","calls":1}"#
    );
    assert_eq!(
        text(&mut machine, "['a', 'b'].map(p => weather.at(p).calls)"),
        "[2,3]"
    );
    let fault = tries(&mut machine, "weather.rain()").unwrap_err();
    assert_eq!(fault.text, "weather has no rain.");
    run(&mut machine, "try { weather.rain() } catch { }").unwrap();
}

#[test]
fn a_strict_host_ends_a_program_that_catches() {
    const SOURCE: &str = r#"
function look() {
  try { weather.rain(); } catch { found = 1; } finally { found = 2; }
}
"#;
    let program = Program::read(SOURCE).unwrap();
    let mut budget = Budget::new(EVENT_STEPS);
    let host = Box::new(Weather {
        is_strict: true,
        ..Weather::default()
    });
    let values = vec![("found".into(), Value::Number(0.0))];
    let mut machine = Machine::new(&program, values, host, &mut budget).unwrap();
    let fault = run(&mut machine, "look()").unwrap_err();
    assert_eq!((&*fault.function, fault.line), ("look", 3));
    assert_eq!(fault.text, "weather has no rain.");
    assert!(!fault.limit);
    assert_eq!(text(&mut machine, "found"), "0");
}

#[test]
fn the_seed_decides_the_random_numbers() {
    let shuffled = |seed| {
        let program = Program::read("").unwrap();
        let host = Box::new(NoAbilities(seed));
        let mut budget = Budget::new(EVENT_STEPS);
        let mut machine = Machine::new(&program, Vec::new(), host, &mut budget).unwrap();
        text(
            &mut machine,
            "Array.from({ length: 5 }, () => Math.random())",
        )
    };
    assert_eq!(shuffled(1), shuffled(1));
    assert_ne!(shuffled(1), shuffled(2));
}

#[test]
fn values_are_small() {
    assert_eq!(size_of::<Value>(), 16);
}
