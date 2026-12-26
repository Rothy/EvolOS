//! Compares programs with what a real JavaScript engine showed for them.
//! `record.mjs` writes the results.

use std::{fs, path::Path};

use evolos_script::{Budget, Machine, NoAbilities, Program, Value};

fn shown(source: &str) -> Vec<String> {
    let program = Program::read(source).unwrap_or_else(|problem| panic!("{problem:?}"));
    let values = vec![("out".to_string(), Value::new_list(Vec::new()))];
    let mut budget = Budget::new(20_000_000);
    let machine = Machine::new(&program, values, Box::new(NoAbilities(1)), &mut budget);
    let machine = machine.unwrap_or_else(|fault| panic!("{fault:?}"));
    let values = machine.values();
    let lines = values[0].1.as_list().expect("out is a list").items();
    lines.iter().map(Value::text).collect()
}

#[test]
fn programs_show_the_same_as_in_a_real_engine() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let show = fs::read_to_string(tests.join("show.js")).unwrap();
    compare(&show, &tests, "\n");
    compare(&show, &tests, "\r\n");
}

fn compare(show: &str, tests: &Path, end: &str) {
    let mut wrong = Vec::new();
    let mut count = 0;
    let mut files: Vec<_> = fs::read_dir(tests.join("cases")).unwrap().collect();
    files.sort_by_key(|file| file.as_ref().unwrap().path());
    for file in files {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|kind| kind != "js") {
            continue;
        }
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let source = format!("{show}{}", fs::read_to_string(&path).unwrap());
        let source = source.replace("\r\n", "\n").replace('\n', end);
        let real = fs::read_to_string(path.with_extension("txt")).unwrap();
        let result = std::panic::catch_unwind(|| shown(&source));
        let Ok(ours) = result else {
            wrong.push(format!("{name}: did not run"));
            continue;
        };
        let real: Vec<&str> = real.lines().collect();
        for index in 0..real.len().max(ours.len()) {
            let (ours, real) = (
                ours.get(index).map(String::as_str),
                real.get(index).copied(),
            );
            count += 1;
            if ours != real {
                wrong.push(format!(
                    "{name}, line {}: {ours:?} instead of {real:?}",
                    index + 1
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(count > 300, "only {count} lines were compared");
}
