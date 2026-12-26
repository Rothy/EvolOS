//! Reading and running need little stack, because a cell has only 256 KiB
//! and the chat uses some of it before.

use std::thread;

use evolos_script::{
    Budget, EVENT_STEPS, Expression, Machine, NoAbilities, Program, Statements, Value,
    json::{self, Json},
};

/// Without all optimization every function needs more.
const STACK: usize = if cfg!(debug_assertions) { 256 } else { 192 } << 10;

fn with_small_stack(run: impl FnOnce() + Send + 'static) {
    let thread = thread::Builder::new().stack_size(STACK);
    thread.spawn(run).unwrap().join().unwrap();
}

#[test]
fn deep_sources_need_little_stack() {
    let pieces = [
        ("(", "1", ")"),
        ("[", "", "]"),
        ("{", "", "}"),
        ("({a:", "1", "})"),
        ("- ", "1", ""),
        ("a=>", "1", ""),
        ("(a=1)=>{return ", "1", "}"),
        ("a=", "1", ""),
        ("a.b(", "1", ")"),
        ("a[", "1", "]"),
        ("a?b:", "1", ""),
        ("1+(", "1", ")"),
        ("a**", "1", ""),
        ("`${", "1", "}`"),
        ("if(a)", ";", ""),
        ("if(a);else ", ";", ""),
        ("for(const a of a)", ";", ""),
        ("for(let i=0;i<1;i++){", "", "}"),
        ("function f(){", "", "}"),
        ("a(()=>{", "", "})"),
        ("try{", "", "}finally{}"),
        ("switch(a){case 1:", "", "}"),
        ("let {a=", "1", "}=a"),
        ("({a:[", "a", "]})=>1"),
        ("((b=", "1", ")=>1)"),
        ("[...", "a", "]"),
    ];
    for (front, middle, back) in pieces {
        for count in [10, 19, 26, 39, 40, 60, 78, 79, 80, 200] {
            let text = format!("{}{middle}{}", front.repeat(count), back.repeat(count));
            with_small_stack(move || {
                drop(Program::read(&text));
                drop(Statements::read(&text, &["a"]));
                drop(Expression::read(&text, &["a"]));
            });
        }
    }
}

#[test]
fn deep_json_needs_little_stack() {
    for (front, back) in [("[", "]"), ("{\"a\":", "}"), ("[{\"a\":", "}]")] {
        for count in [40, 50, 99, 100, 200] {
            let text = format!("{}1{}", front.repeat(count), back.repeat(count));
            with_small_stack(move || {
                if let Ok(json) = json::read_kindly(&text) {
                    let value = json.value();
                    assert_eq!(Json::of(&value).write(false), text);
                    drop(json.clone().write(true));
                }
            });
        }
    }
}

#[test]
fn deep_runs_need_little_stack() {
    with_small_stack(|| {
        let source = "
            function down(n) { return n > 0 ? 1 + down(n - 1) : 0; }
            function lists(n) { return n > 0 ? [1].map(() => lists(n - 1)) : 0; }
            function sorts(n) { return n > 0 ? [2, 1].toSorted(() => sorts(n - 1)) && 1 : 1; }
            function end() { return end() + 1; }
            let deep = [];
            for (let i = 0; i < 20000; i++) deep = [deep];
        ";
        let program = Program::read(source).unwrap();
        let mut budget = Budget::new(EVENT_STEPS);
        let host = Box::new(NoAbilities(1));
        let mut machine = Machine::new(&program, Vec::new(), host, &mut budget).unwrap();
        let mut value = |text: &str| {
            let what = Expression::read(text, &[]).unwrap();
            machine.value(&what, &[], &mut Budget::new(EVENT_STEPS))
        };
        assert_eq!(value("down(200)").unwrap().as_number(), Some(200.0));
        value("lists(100)").unwrap();
        value("sorts(8)").unwrap();
        assert!(value("end()").unwrap_err().limit);
        value("structuredClone(deep)").unwrap();
        assert!(value("JSON.stringify(deep)").is_err());
        let deep: Value = value("deep").unwrap();
        drop(Json::of(&deep));
        drop(value("String(deep)"));
        let snapshot = machine.snapshot();
        assert!(!machine.changed(&snapshot));
        machine.restore(&snapshot);
    });
}
