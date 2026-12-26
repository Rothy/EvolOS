//! Programs that never end, need too much memory or hold themselves.

use std::time::{Duration, Instant};

use evolos_script::{
    Budget, EVENT_STEPS, Expression, Fault, Machine, NoAbilities, Program, Statements, Value, json,
};

fn machine(source: &str) -> Machine {
    let program = Program::read(source).unwrap_or_else(|problem| panic!("{problem:?}"));
    let values = vec![("x".into(), Value::Null)];
    let mut budget = Budget::new(EVENT_STEPS);
    Machine::new(&program, values, Box::new(NoAbilities(1)), &mut budget).unwrap()
}

fn run(machine: &mut Machine, text: &str) -> Result<(), Fault> {
    let what = Statements::read(text, &[]).unwrap_or_else(|problem| panic!("{problem:?}"));
    machine.run(&what, &[], &mut Budget::new(EVENT_STEPS))
}

fn value(machine: &mut Machine, text: &str) -> String {
    let what = Expression::read(text, &[]).unwrap();
    let value = machine.value(&what, &[], &mut Budget::new(EVENT_STEPS));
    value.unwrap().text()
}

/// Runs in a machine of its own that has to work afterwards.
fn stops(text: &str) {
    let mut machine = machine("function again(n) { return again(n + 1) + 1; }");
    let start = Instant::now();
    let fault = run(&mut machine, text).expect_err(text);
    assert!(fault.limit, "{text}: {fault:?}");
    let time = start.elapsed();
    assert!(time < Duration::from_secs(20), "{text} took {time:?}");
    run(&mut machine, "x = null").unwrap();
    assert_eq!(value(&mut machine, "[1, 2].map(n => n * 2).join()"), "2,4");
}

#[test]
fn an_endless_program_names_its_line() {
    let mut machine = machine("function f() {\n  let n = 0;\n  while (true) n++;\n}");
    let call = Expression::read("f()", &[]).unwrap();
    for steps in 1000..1010 {
        let fault = machine.value(&call, &[], &mut Budget::new(steps));
        assert_eq!(fault.unwrap_err().line, 3);
    }
}

#[test]
fn endless_programs_stop() {
    stops("while (true) {}");
    stops("for (;;) {}");
    stops("for (;;) { try { null.a } catch (e) {} }");
    stops("while (true) { try { throw 1 } finally { continue } }");
    stops("try { while (true) {} } catch (e) { x = 1 }");
    stops("try { while (true) {} } finally { while (true) {} }");
    stops("again(0)");
    stops("try { again(0) } catch (e) {}");
    stops("const f = () => [1].map(f); f()");
    stops("const f = () => [2, 1].sort(f); f()");
    stops("const f = () => 'a'.replace('a', f); f()");
    stops("const list = [1]; for (const one of list) list.push(one)");
    stops("const set = new Set([0]); for (const one of set) { set.delete(one); set.add(one + 1) }");
    stops("const l = Array(1000).fill(1); while (true) l.map(a => a)");
    stops("const l = Array(100000).fill('ab'); while (true) l.join('').split('a').reverse()");
    stops("const l = Array(100000).fill(1); while (true) l.indexOf(2)");
    stops("const t = 'ab'.repeat(500000); while (true) t.indexOf('ba' + 'ba'.repeat(999) + 'x')");
    stops("const l = Array(30000).fill(1); while (true) JSON.parse(JSON.stringify(l))");
    stops("const l = Array(50000).fill({ a: 1 }); while (true) structuredClone(l)");
    stops("const t = 'x'.repeat(1000000); while (true) t.length + t[999999] + (t === t + 'a')");
    stops("const t = '♠'.repeat(300000); while (true) t[299999]");
    stops("const l = Array(100000).fill(1); while (true) Math.max(...l)");
    stops("const l = Array(100000).fill(1); while (true) { l.shift(); l.unshift(1) }");
    stops("const l = Array(100000).fill(1); while (true) l.splice(0, 1, 1)");
}

#[test]
fn memory_has_an_end() {
    stops("let t = 'x'; while (true) t += t");
    stops("let l = [1]; while (true) l = [...l, ...l]");
    stops("let l = [1]; while (true) l.push(...l)");
    stops("const l = []; while (true) l.push(l.length)");
    stops("const l = []; while (true) l.push({ a: [] })");
    stops("const o = {}; for (let i = 0; ; i++) o['k' + i] = i");
    stops("const m = new Map(); for (let i = 0; ; i++) m.set(i, i)");
    stops("const l = []; for (let i = 0; ; i++) l.push(() => i)");
    stops("'x'.repeat(1e9)");
    stops("'x'.repeat(1e5).split('').map(() => 'x'.repeat(1e5))");
    stops("'x'.padStart(1e9)");
    stops("Array(1e9).fill(0)");
    stops("Array.from({ length: 1e9 }, () => 0)");
    stops("Array.from({ length: 1e9 })");
    stops("const l = []; l[1e9] = 1");
    stops("const l = []; l.length = 1e9");
    stops("let l = [1]; for (;;) l = l.concat(l)");
    stops("let l = [1]; for (;;) l = [l, l].flat()");
    stops(
        "let l = ['aaaaaaaaaaaaaaaa']; for (let i = 0; i < 40; i++) l = [l, l]; JSON.stringify(l)",
    );
    stops("let l = [1]; for (let i = 0; i < 40; i++) l = [l, l]; structuredClone(l); String(l)");
    stops("let l = [1]; for (let i = 0; i < 40; i++) l = [l, l]; l.flat(Infinity)");
    stops("let t = 'a'.repeat(1000); for (;;) t = t.replaceAll('a', t)");
    stops("let t = 'a'.repeat(1000000); const l = []; for (;;) l.push(t.toUpperCase())");
    stops("x = []; const f = () => { x.push(f); f() }; f()");
}

/// A frame needs at most what the budget allows, also for one built in call.
#[test]
fn one_step_is_never_long() {
    let start = Instant::now();
    let mut machine = machine("const l = Array.from({ length: 20000 }, (_, i) => i % 7);");
    let what = Statements::read("while (true) l.toSorted()", &[]).unwrap();
    let mut budget = Budget::new(100_000);
    machine.run(&what, &[], &mut budget).unwrap_err();
    assert_eq!(budget.steps, 0);
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn values_that_hold_themselves_are_no_problem() {
    let mut machine =
        machine("const loop = { name: 'loop' }; loop.self = loop; loop.list = [loop];");
    run(&mut machine, "x = [loop, new Map([[loop, loop]])]").unwrap();
    let snapshot = machine.snapshot();
    assert!(!machine.changed(&snapshot));
    run(&mut machine, "x[0].self.self.name = 'other'").unwrap();
    assert!(machine.changed(&snapshot));
    machine.restore(&snapshot);
    assert!(!machine.changed(&snapshot));
    assert_eq!(value(&mut machine, "x[0].self.list[0].name"), "loop");
    assert_eq!(
        value(&mut machine, "x[0].self === x[0] && x[1].has(x[0])"),
        "true"
    );
    assert_eq!(value(&mut machine, "x[0] === loop"), "true");
    assert_eq!(
        value(&mut machine, "structuredClone(loop).self.self.name"),
        "loop"
    );
    let fault = run(&mut machine, "JSON.stringify(loop)").unwrap_err();
    assert!(!fault.limit && fault.text.contains("itself"), "{fault:?}");
    run(
        &mut machine,
        "const l = []; l.push(l); x = String(l) + l.join() + `${l}`",
    )
    .unwrap();
    assert_eq!(value(&mut machine, "x"), "");
    run(
        &mut machine,
        "const l = []; l.push(l, 1); l.push(l); x = l.flat().length",
    )
    .unwrap();
    assert_eq!(value(&mut machine, "x"), "7");
    let whole = Expression::read("loop", &[]).unwrap();
    let whole = machine.value(&whole, &[], &mut Budget::new(100)).unwrap();
    assert!(whole.equal(&whole));
    assert!(json::Json::of(&whole).write(false).len() < 1_000_000);
    let _ = (whole.text(), whole.number(), format!("{whole:?}").len());
}

#[test]
fn deep_values_need_no_deep_stack() {
    let deep = "let l = []; for (let i = 0; i < 20000; i++) l = i % 2 ? [l] : { l }; x = l;";
    let mut machine = machine("");
    run(&mut machine, deep).unwrap();
    let snapshot = machine.snapshot();
    assert!(!machine.changed(&snapshot));
    machine.restore(&snapshot);
    assert!(!machine.changed(&snapshot));
    let whole = Expression::read("x", &[]).unwrap();
    let whole = machine.value(&whole, &[], &mut Budget::new(100)).unwrap();
    let _ = (whole.text().len(), format!("{whole:?}").len());
    let _ = json::Json::of(&whole).write(true);
    for text in [
        "JSON.stringify(x)",
        "structuredClone(x)",
        "String(x)",
        "[x].flat(1e9)",
        "[x] == 'a'",
    ] {
        if let Err(fault) = run(&mut machine, text) {
            assert!(!fault.text.is_empty());
        }
    }
    run(&mut machine, "x = null").unwrap();
    drop((snapshot, machine));
    assert!(whole.as_list().is_some());
}

/// Would need far more than the limit if anything stayed.
#[test]
fn nothing_stays_after_a_long_time() {
    let mut machine = machine(
        "let kept = null;
        function frame() {
          const a = { big: Array(100).fill(0), text: 'x'.repeat(500) };
          const b = { a, back: () => a };
          a.b = b;
          kept = [a, b];
          x = { kept, map: new Map([[a, b]]) };
          try { JSON.parse('{'); } catch (error) { a.error = error; }
        }",
    );
    let frame = Statements::read("for (let i = 0; i < 100; i++) frame()", &[]).unwrap();
    for _ in 0..500 {
        let result = machine.run(&frame, &[], &mut Budget::new(EVENT_STEPS));
        result.unwrap();
    }
}

#[test]
fn values_from_outside_count_too() {
    let mut machine = machine("const all = [];");
    let place = Expression::read("x", &[]).unwrap();
    let large = Value::new_text(&"x".repeat(1_000_000));
    let mut budget = Budget::new(1000);
    let mut result = Ok(());
    for _ in 0..20 {
        result = result
            .and_then(|()| machine.set(&place, &[], large.clone(), &mut budget))
            .and_then(|()| run(&mut machine, "all.push(x)"));
    }
    assert!(result.unwrap_err().limit);
}
