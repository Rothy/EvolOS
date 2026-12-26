//! Measures how long programs take:
//! `cargo run --release --target <host> -p evolos-script --example speed`

use std::time::Instant;

use evolos_script::{Budget, Expression, Machine, NoAbilities, Program};

const PROGRAM: &str = "
const cards = Array.from({ length: 52 }, (_, i) => ({ id: i, rank: i % 13, suit: i % 4, up: true }));
const text = JSON.stringify(cards);
function loop(n) { let sum = 0; for (let i = 0; i < n; i++) sum += i % 7; return sum; }
function call(n) { return n < 2 ? n : call(n - 1) + call(n - 2); }
function places(n) { let sum = 0; for (let i = 0; i < n; i++) sum += cards[i % 52].rank; return sum; }
function change(n) { for (let i = 0; i < n; i++) cards[i % 52].rank++; return n; }
function pieces(n) { let text = ''; for (let i = 0; i < n; i++) text += 'x'; return text.length; }
function methods(n) { let sum = 0; for (let i = 0; i < n; i++) sum += cards.filter(card => card.suit === 1).length; return sum; }
function sorts(n) { for (let i = 0; i < n; i++) cards.toSorted((a, b) => a.rank - b.rank); return n; }
function spreads(n) { let all = []; for (let i = 0; i < n; i++) all = cards.map(card => ({ ...card, up: false })); return all.length; }
function writes(n) { for (let i = 0; i < n; i++) JSON.stringify(cards); return n; }
function reads(n) { for (let i = 0; i < n; i++) JSON.parse(text); return n; }
function numbers(n) { const l = Array(n).fill(1); return JSON.stringify(l).length; }
function parsed(n) { return JSON.parse('[1' + ',1'.repeat(n) + ']').length; }
";

fn main() {
    let start = Instant::now();
    let program = Program::read(PROGRAM).unwrap();
    println!(
        "{:>9.3} ms  read the program",
        start.elapsed().as_secs_f64() * 1e3
    );
    let mut budget = Budget::new(u32::MAX);
    let start = Instant::now();
    let machine = Machine::new(&program, Vec::new(), Box::new(NoAbilities(1)), &mut budget);
    let mut machine = machine.unwrap();
    println!(
        "{:>9.3} ms  begin a machine",
        start.elapsed().as_secs_f64() * 1e3
    );
    for call in [
        "loop(1000000)",
        "call(25)",
        "places(1000000)",
        "change(1000000)",
        "pieces(100000)",
        "methods(1000)",
        "sorts(1000)",
        "spreads(1000)",
        "writes(1000)",
        "reads(1000)",
        "numbers(30000)",
        "parsed(30000)",
    ] {
        let what = Expression::read(call, &[]).unwrap();
        let mut budget = Budget::new(u32::MAX);
        let start = Instant::now();
        machine.value(&what, &[], &mut budget).unwrap();
        let time = start.elapsed().as_secs_f64();
        let steps = u32::MAX - budget.steps;
        let each = time * 1e9 / f64::from(steps);
        println!(
            "{:>9.3} ms  {call}, {steps} steps of {each:.1} ns",
            time * 1e3
        );
    }
    let what = Expression::read("cards[n].rank * 20 + 40", &["n"]).unwrap();
    let mut budget = Budget::new(u32::MAX);
    let start = Instant::now();
    for index in 0..100_000 {
        let place = evolos_script::Value::Number(f64::from(index % 52));
        machine.value(&what, &[place], &mut budget).unwrap();
    }
    println!(
        "{:>9.3} ms  100000 values for a view",
        start.elapsed().as_secs_f64() * 1e3
    );
    let start = Instant::now();
    let snapshot = machine.snapshot();
    machine.changed(&snapshot);
    println!(
        "{:>9.3} ms  a snapshot, compared",
        start.elapsed().as_secs_f64() * 1e3
    );
}
