//! No work without steps for it, and no memory above the limit, however large
//! the texts, lists and objects are.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    fs,
    path::Path,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use evolos_script::{
    Budget, EVENT_STEPS, Host, MEMORY, Machine, NoAbilities, Program, Statements, Value,
};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: Everything goes to the allocator of the system.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let now = NOW.fetch_add(layout.size(), Relaxed) + layout.size();
        PEAK.fetch_max(now, Relaxed);
        // SAFETY: The caller keeps the rules of `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), Relaxed);
        // SAFETY: The caller keeps the rules of `dealloc`.
        unsafe { System.dealloc(place, layout) }
    }
}

#[global_allocator]
static HEAP: Counting = Counting;

/// Only one test at a time measures.
static ALONE: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    ALONE.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// About 10 in the cell. This leaves room for a machine that does other
/// things as well, and work without steps is far above it.
const NANOSECONDS: u32 = 200;
/// What is made while a text is written or read counts only at the end.
const MOST: usize = MEMORY * 2;

/// Large values of all kinds. Together they leave most of the memory free.
const VALUES: &str = "
    const long = 'x'.repeat(300000), other = 'x'.repeat(299999) + 'y', front = 'y' + long.slice(1);
    const wide = '♠'.repeat(100000), spaces = ' '.repeat(300000), digits = '1'.repeat(300000);
    const quotes = '\"'.repeat(100000), commas = 'a,'.repeat(20000), json = '[' + '1,'.repeat(9999) + '1]';
    const deep = '['.repeat(90) + ']'.repeat(90), key = 'k'.repeat(300);
    let numbers = Array.from({ length: 20000 }, (_, i) => i * 7 % 20000);
    let texts = Array(10000).fill(long), names = Array.from({ length: 2000 }, (_, i) => 'k' + i);
    let same = Array.from({ length: 200 }, (_, i) => key + i), nested = [numbers, [numbers, [texts]]];
    let object = Object.fromEntries(names.map((name, i) => [name, i]));
    let places = Object.fromEntries(names.map((name, i) => [2000 - i, i]));
    let set = new Set(numbers.slice(0, 4000)), map = new Map(names.map(name => [name, long]));
    let near = new Set(Array.from({ length: 1000 }, (_, i) => i * 4294967296));
    let gaps = new Set(names);
    for (const name of names) if (name !== 'k1999') gaps.delete(name);
    let list = [], empty = {}, result = null;
    const less = (a, b) => a < b ? -1 : 1, one = a => a;
";
const NAMES: &[&str] = &[
    "long", "other", "front", "wide", "spaces", "digits", "quotes", "commas", "json", "deep",
    "key", "numbers", "texts", "names", "same", "nested", "object", "places", "set", "map", "near",
    "gaps", "list", "empty", "less", "one",
];
const SMALL: &[&str] = &[
    "0",
    "1",
    "-1",
    "3",
    "0.5",
    "1e9",
    "-1e9",
    "1e300",
    "NaN",
    "Infinity",
    "'x'",
    "''",
    "' '",
    "'♠'",
    "null",
    "undefined",
    "true",
    "[]",
    "[1]",
    "{ length: 1e9 }",
    "'  '",
    "'k1'",
    "36",
    "100",
];
const SPACES: &[&str] = &[
    "Math", "JSON", "Object", "Array", "String", "Number", "Map", "console",
];
/// What the built-in functions that are programs themselves are called.
const PRELUDE: &[&str] = &[
    "from",
    "forEach",
    "map",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "some",
    "every",
    "reduce",
    "reduceRight",
    "flatMap",
    "sort",
    "toSorted",
    "replace",
    "replaceAll",
    "groupBy",
];
const FORMS: &[&str] = &[
    "a + b",
    "a - b",
    "a * b",
    "a % b",
    "a ** b",
    "a | b",
    "a >>> b",
    "a === b",
    "a !== b",
    "a == b",
    "a != b",
    "a < b",
    "a >= b",
    "a in b",
    "a[b]",
    "a?.[b]",
    "a?.length",
    "-a",
    "+a",
    "~a",
    "!a",
    "typeof a",
    "`${a}${b}`",
    "[...a, ...b]",
    "({ ...a, ...b })",
    "({ [a]: b })",
    "Math.max(...a)",
    "String(a)",
    "Number(a)",
    "Boolean(a)",
    "Array(a)",
    "Object(a)",
    "new Set(a)",
    "new Map(a)",
    "new Error(a)",
    "parseInt(a, b)",
    "parseFloat(a)",
    "isNaN(a)",
    "isFinite(a)",
    "structuredClone(a)",
    "structuredClone([a, b])",
    "one(...a)",
    "JSON.stringify(a, b, c)",
    "JSON.stringify([a, b], null, 1)",
    "JSON.stringify({ a, b }, names)",
    "JSON.parse(a + b)",
    "JSON.parse(JSON.stringify(a))",
    "Object.fromEntries(Object.entries(a))",
    "Object.assign({}, a, b)",
    "[a, result]",
    "({ a, result })",
    "() => a",
];
const STATEMENTS: &[&str] = &[
    "a[b] = c;",
    "a[b] += c;",
    "a[b]++;",
    "a[b] = a;",
    "a.length = b;",
    "delete a[b];",
    "a += b;",
    "a++;",
    "a.push(...b);",
    "const [first, ...rest] = a; result = rest;",
    "const { k1, ...rest } = a; result = rest;",
    "for (const item of a) result = item;",
    "for (const name in a) result = name;",
    "switch (a) { case b: result = 1; break; case c: result = 2; }",
    "throw a;",
    "for (const item of a) { a.delete(item); a.add(b); }",
    "try { throw a; } catch (error) { result = String(error); }",
];

fn machine(source: &str) -> Machine {
    let program = Program::read(source).unwrap_or_else(|problem| panic!("{problem:?}"));
    let mut budget = Budget::new(EVENT_STEPS);
    let host = Box::new(NoAbilities(1));
    Machine::new(&program, Vec::new(), host, &mut budget).unwrap()
}

struct Measured {
    time: Duration,
    steps: u32,
    bytes: usize,
    /// The text of the mistake, or nothing.
    end: String,
}

impl Measured {
    fn is_slow(&self) -> bool {
        let fair = self.steps * Duration::from_nanos(NANOSECONDS.into());
        self.time > Duration::from_millis(5) + fair
    }
}

fn measure(source: &str, text: &str, steps: u32) -> Measured {
    let mut machine = machine(source);
    let what = Statements::read(text, &[]).unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
    let mut budget = Budget::new(steps);
    let before = NOW.load(Relaxed);
    PEAK.store(before, Relaxed);
    let start = Instant::now();
    let result = machine.run(&what, &[], &mut budget);
    Measured {
        time: start.elapsed(),
        steps: steps - budget.steps,
        bytes: PEAK.load(Relaxed) - before,
        end: result.map_or_else(|fault| fault.text, |_| String::new()),
    }
}

/// Measures again if it was slow, because something else may have been running.
fn check(source: &str, text: &str, steps: u32) -> Result<Measured, String> {
    let mut measured = measure(source, text, steps);
    for _ in 0..3 {
        if !measured.is_slow() {
            break;
        }
        measured = measure(source, text, steps);
    }
    let Measured { time, steps, .. } = measured;
    if measured.is_slow() {
        return Err(format!("{text}: {time:?} for only {steps} steps"));
    }
    if measured.bytes > MOST {
        return Err(format!("{text}: {} KiB", measured.bytes >> 10));
    }
    Ok(measured)
}

/// The names of all built-in functions, from their source.
fn members() -> Vec<String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/built_in");
    let files = fs::read_dir(folder).unwrap();
    let text: String = files
        .map(|file| fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    let pieces = text.split("native(").skip(1);
    let names = pieces.filter_map(|piece| piece.trim_start().strip_prefix('"')?.split('"').next());
    let names = names.chain(PRELUDE.iter().copied()).map(str::to_string);
    let mut names: Vec<String> = names.collect();
    names.sort();
    names.dedup();
    assert!(names.len() > 90, "{names:?}");
    names
}

struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % below
    }

    fn value(&mut self) -> &'static str {
        match self.next(3) {
            0 => SMALL[self.next(SMALL.len())],
            _ => NAMES[self.next(NAMES.len())],
        }
    }
}

fn setting(name: &str, usual: u64) -> u64 {
    std::env::var(name).map_or(usual, |text| text.parse().unwrap())
}

/// Every built-in function and operator, with values that fit or do not fit.
#[test]
fn nothing_takes_longer_than_its_steps() {
    let _alone = alone();
    let mut calls: Vec<String> = Vec::new();
    for member in members() {
        for space in SPACES {
            calls.push(format!("result = {space}.{member}(a, b, c);"));
        }
        for name in NAMES {
            for arguments in ["", "a", "a, b", "a, b, c"] {
                calls.push(format!("result = {name}.{member}({arguments});"));
            }
        }
    }
    let forms = FORMS.iter().map(|form| format!("result = {form};"));
    let forms = forms.chain(STATEMENTS.iter().map(|text| (*text).to_string()));
    let forms: Vec<String> = forms.collect();
    let mut random = Random(0x7777_1234_5678_9abc ^ setting("SEED", 0));
    let mut problems = Vec::new();
    let mut most = (0, String::new());
    for round in 0..setting("ROUNDS", 500) {
        let from = if round % 3 == 0 { &forms } else { &calls };
        let what = &from[random.next(from.len())];
        let (a, b, c) = (random.value(), random.value(), random.value());
        // Constants cannot be written, but a copy of them can.
        let text = format!(
            "for (;;) {{ let a = {a}, b = {b}, c = {c}; try {{ {what} }} catch (error) {{ }} }}"
        );
        // Not every space has every name.
        if Statements::read(&text, &[]).is_err() {
            continue;
        }
        let measured = match check(VALUES, &text, 200_000) {
            Ok(measured) => measured,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        let each = measured.time.as_nanos() / u128::from(measured.steps.max(100_000));
        if each > most.0 {
            most = (each, text);
        }
    }
    println!("At most {} ns for a step: {}", most.0, most.1);
    assert!(
        problems.is_empty(),
        "{}",
        problems.join(
            "
"
        )
    );
}

const TOO_LONG: &str = "takes too long";
const TOO_LARGE: &str = "memory";

/// One statement on large values, and how it has to end.
#[test]
fn large_values_are_paid_or_refused() {
    let _alone = alone();
    let cases = [
        // Each once took seconds for a few steps, or many times the memory.
        ("for (;;) if (long === other) result = 1;", TOO_LONG),
        ("for (;;) if (long < other) result = 1;", TOO_LONG),
        ("for (;;) if (texts.includes(other)) result = 1;", TOO_LONG),
        (
            "for (;;) if (texts.indexOf(other) >= 0) result = 1;",
            TOO_LONG,
        ),
        ("for (;;) if ([long] == other) result = 1;", TOO_LONG),
        ("for (;;) result = digits - 0;", TOO_LONG),
        ("for (;;) result = +spaces;", TOO_LONG),
        ("for (;;) result = long.startsWith(other);", TOO_LONG),
        ("for (;;) result = key.indexOf(long);", TOO_LONG),
        ("for (;;) result = key.replace(long, '');", TOO_LONG),
        ("for (;;) result = gaps.values();", TOO_LONG),
        ("for (;;) for (const name of gaps) result = name;", TOO_LONG),
        ("for (;;) result = near.has(4294967296 * 5000);", TOO_LONG),
        (
            "for (;;) try { new Map(numbers); } catch (error) { }",
            TOO_LONG,
        ),
        ("for (;;) JSON.stringify(object, names);", TOO_LONG),
        (
            "for (;;) switch (long) { case other: result = 1; }",
            TOO_LONG,
        ),
        ("result = numbers.join(long);", TOO_LARGE),
        ("result = commas.replaceAll(',', long);", TOO_LARGE),
        ("result = long.repeat(1000);", TOO_LARGE),
        ("result = 'x'.repeat(1e9);", TOO_LARGE),
        ("result = 'x'.padStart(1e9, long);", TOO_LARGE),
        ("result = 'x'.padEnd(1e9);", TOO_LARGE),
        (
            "result = long; for (;;) result = result + result;",
            TOO_LARGE,
        ),
        (
            "result = long; for (;;) result = `${result}${result}`;",
            TOO_LARGE,
        ),
        (
            "result = long; for (;;) result = result.concat(result);",
            TOO_LARGE,
        ),
        ("result = long.split('');", TOO_LARGE),
        ("result = [...long];", TOO_LARGE),
        ("result = String(texts);", TOO_LARGE),
        ("result = JSON.stringify(texts);", TOO_LARGE),
        ("result = structuredClone(Array(1e6).fill(0));", TOO_LARGE),
        ("result = Array(1e6).fill(0);", TOO_LARGE),
        ("result = Array.from({ length: 1e6 });", TOO_LARGE),
        (
            "result = numbers; for (;;) result = [result, result].flat();",
            TOO_LARGE,
        ),
        (
            "result = numbers; for (;;) result = result.concat(result);",
            TOO_LARGE,
        ),
        (
            "result = JSON.parse('[' + '[],'.repeat(200000) + '0]');",
            TOO_LARGE,
        ),
    ];
    let mut problems = Vec::new();
    for (text, end) in cases {
        match check(VALUES, text, EVENT_STEPS / 10) {
            Ok(measured) if measured.end.contains(end) => {}
            Ok(measured) => problems.push(format!("{text}: {:?}", measured.end)),
            Err(problem) => problems.push(problem),
        }
    }
    assert!(
        problems.is_empty(),
        "{}",
        problems.join(
            "
"
        )
    );
}

struct Small;

impl Host for Small {
    fn abilities(&self) -> &[&str] {
        &[]
    }

    fn call(&mut self, _: &str, _: &str, _: &[Value]) -> Result<Value, String> {
        Err("There is nothing.".to_string())
    }

    fn seed(&mut self) -> u64 {
        1
    }

    fn memory(&self) -> usize {
        MEMORY / 4
    }
}

#[test]
fn the_host_chooses_the_memory() {
    let _alone = alone();
    let program = Program::read("let text = 'x'.repeat(1000000);").unwrap();
    let mut budget = Budget::new(EVENT_STEPS);
    let mut machine = Machine::new(&program, Vec::new(), Box::new(Small), &mut budget).unwrap();
    let what = Statements::read("text = text + text;", &[]).unwrap();
    let fault = machine.run(&what, &[], &mut budget).unwrap_err();
    assert!(fault.limit && fault.text.contains(TOO_LARGE), "{fault:?}");
}
