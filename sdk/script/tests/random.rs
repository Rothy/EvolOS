//! Broken programs give a problem or a fault, but never stop the cell.

use std::{fs, path::Path};

use evolos_script::{
    Budget, Expression, Machine, NoAbilities, Program, Statements, Value,
    json::{self, Json},
};

struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % below.max(1)
    }
}

fn sources() -> Vec<String> {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let show = fs::read_to_string(tests.join("show.js")).unwrap();
    let cases = fs::read_dir(tests.join("cases")).unwrap();
    let paths = cases.map(|file| file.unwrap().path());
    let mut paths: Vec<_> = paths
        .filter(|path| path.extension().unwrap() == "js")
        .collect();
    paths.sort();
    let text = paths.iter().map(|path| fs::read_to_string(path).unwrap());
    text.map(|text| format!("{show}{text}")).collect()
}

fn try_all(source: &str) {
    if let Ok(program) = Program::read(source) {
        let values = vec![("out".to_string(), Value::new_list(Vec::new()))];
        let mut budget = Budget::new(200_000);
        let machine = Machine::new(&program, values, Box::new(NoAbilities(3)), &mut budget);
        if let Ok(machine) = machine {
            let snapshot = machine.snapshot();
            assert!(!machine.changed(&snapshot));
        }
    }
    let _ = Statements::read(source, &["a"]);
    let _ = Expression::read(source, &["a"]);
    let _ = json::read_kindly(source);
}

/// The words of all cases, to put them where they do not belong.
fn words(sources: &[String]) -> Vec<&str> {
    let words = sources
        .iter()
        .flat_map(|source| source.split_inclusive(|letter: char| !letter.is_alphanumeric()));
    words.filter(|word| !word.trim().is_empty()).collect()
}

#[test]
fn changed_programs_never_panic() {
    let sources = sources();
    let words = words(&sources);
    let mut random = Random(0x1234_5678_9abc_def1);
    let rounds = std::env::var("ROUNDS").map_or(500, |rounds| rounds.parse().unwrap());
    for _ in 0..rounds {
        let mut letters: Vec<char> = sources[random.next(sources.len())].chars().collect();
        for _ in 0..=random.next(4) {
            let at = random.next(letters.len());
            let end = (at + random.next(12)).min(letters.len());
            match random.next(4) {
                0 => drop(letters.drain(at..end)),
                1 => {
                    let word = words[random.next(words.len())];
                    letters.splice(at..end, word.chars());
                }
                2 => {
                    let copy = letters[at..end].to_vec();
                    let to = random.next(letters.len());
                    letters.splice(to..to, copy);
                }
                _ => letters.truncate(if random.next(4) == 0 {
                    at
                } else {
                    letters.len()
                }),
            }
            if letters.is_empty() {
                break;
            }
        }
        try_all(&letters.into_iter().collect::<String>());
    }
}

#[test]
fn single_changed_lines_run() {
    let sources = sources();
    let words = words(&sources);
    let lines: Vec<&str> = sources.iter().flat_map(|source| source.lines()).collect();
    let mut random = Random(0xfeed_beef_cafe_1235);
    let mut ran = 0;
    let program =
        Program::read("let list = [1, 2, 3], text = 'text', card = { rank: 1 };").unwrap();
    let rounds = std::env::var("ROUNDS").map_or(5000, |rounds| rounds.parse().unwrap());
    for _ in 0..rounds {
        let mut parts: Vec<&str> = lines[random.next(lines.len())]
            .split_inclusive(|letter: char| !letter.is_alphanumeric())
            .collect();
        let at = random.next(parts.len());
        if at < parts.len() {
            parts[at] = words[random.next(words.len())];
        }
        let Ok(statements) = Statements::read(&parts.concat(), &["show", "a"]) else {
            continue;
        };
        let mut budget = Budget::new(100_000);
        let host = Box::new(NoAbilities(3));
        let mut machine = Machine::new(&program, Vec::new(), host, &mut budget).unwrap();
        let locals = [Value::Null, Value::new_list(vec![Value::Number(1.0)])];
        ran += 1;
        let _ = machine.run(&statements, &locals, &mut budget);
    }
    assert!(ran > rounds / 10, "only {ran} ran");
}

#[test]
fn random_letters_never_panic() {
    let mut random = Random(0x5555_1234_aaaa_4321);
    let signs: Vec<char> =
        "(){}[]<>=!&|+-*/%?:;,.`'\"\\$#@~^ \n\t0123456789abexnuµß♠😀_\u{0}\u{feff}\u{2028}"
            .chars()
            .collect();
    for _ in 0..10_000 {
        let length = random.next(60);
        let text: String = (0..length)
            .map(|_| signs[random.next(signs.len())])
            .collect();
        try_all(&text);
    }
}

#[test]
fn deep_sources_are_a_problem_and_no_crash() {
    let pieces = [
        ("(", ")"),
        ("[", "]"),
        ("{", "}"),
        ("({a:", "})"),
        ("-", ""),
        ("!", ""),
        ("- ", ""),
        ("a=>", ""),
        ("a=", ""),
        ("a.b(", ")"),
        ("a[", "]"),
        ("a?", ":b"),
        ("a?b:", ""),
        ("a+(", ")"),
        ("a**", ""),
        ("`${", "}`"),
        ("if(a)", ""),
        ("if(a);else ", ""),
        ("while(a)", ""),
        ("for(;;)", ""),
        ("x:", ""),
        ("function f(){", "}"),
        ("()=>{", "}"),
        ("try{", "}finally{}"),
        ("switch(a){case 1:", "}"),
        ("do ", " while(a)"),
        ("typeof ", ""),
        ("new Set(", ")"),
        ("let [", "]=a"),
        ("({a:[", "]})=>1"),
        ("...", ""),
        ("a||", ""),
        ("a??", ""),
        ("a,", ""),
        ("delete a.", ""),
        ("void ", ""),
        ("a in ", ""),
        ("a&&(", ")"),
        ("(a,", ")"),
        ("[...", "]"),
        ("a?.b(", ")"),
        ("((b=", ")=>1)"),
        ("a<", ""),
    ];
    for (front, back) in pieces {
        for count in [50, 90, 5000] {
            for middle in ["", "a", "1", "a;"] {
                let text = format!("{}{middle}{}", front.repeat(count), back.repeat(count));
                try_all(&text);
                try_all(&format!("{}{middle}", front.repeat(count)));
                try_all(&format!("x = {text}"));
            }
        }
    }
}

#[test]
fn deep_chains_that_are_common_work() {
    let sum = format!("let s = 0{};", " + 1".repeat(5000));
    let calls = format!("let y = [1]{};", ".concat(1)".repeat(1000));
    let choices = format!("let z = {}0;", "x === 1 ? 2 : ".repeat(50));
    let cases = format!(
        "if (x === 0) x = 1;{}",
        " else if (x === 1) x = 2;".repeat(500)
    );
    for source in [sum, calls, choices, cases] {
        let source = format!("let x = 0; {source}");
        let program = Program::read(&source);
        let program = program.unwrap_or_else(|problem| panic!("{problem:?} in {}", &source[..40]));
        let mut budget = Budget::new(1_000_000);
        Machine::new(&program, Vec::new(), Box::new(NoAbilities(3)), &mut budget).unwrap();
    }
}

#[test]
fn changed_json_never_panics() {
    let text = r#"{"a": [1, -2.5e3, "teä😀xt\n", null, true], "b": {"c": {}, "d": []}}"#;
    let whole = json::read(text).unwrap();
    assert_eq!(
        json::read(&whole.write(true)).unwrap().write(false),
        whole.write(false)
    );
    let mut random = Random(99);
    for _ in 0..20_000 {
        let mut bytes = text.as_bytes().to_vec();
        for _ in 0..=random.next(3) {
            let at = random.next(bytes.len());
            match random.next(3) {
                0 => bytes[at] = b"{}[]\",:\\u0e-. /*'a"[random.next(18)],
                1 if bytes.len() > 1 => drop(bytes.remove(at)),
                _ => bytes.truncate(at.max(1)),
            }
        }
        let text = String::from_utf8_lossy(&bytes);
        let _ = json::read(&text).map(|json| Json::of(&json.value()).write(true));
        let _ = json::read_kindly(&text).map(|json| json.write(false));
    }
    for (front, back) in [("[", "]"), ("{\"a\":", "}")] {
        let deep = format!("{}1{}", front.repeat(100_000), back.repeat(100_000));
        let problem = json::read(&deep).unwrap_err();
        assert_eq!(problem.line, 1);
        assert!(json::read_kindly(&deep).is_err());
    }
}
