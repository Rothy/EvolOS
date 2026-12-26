//! Whether parts work together.

use alloc::{format, string::String, vec::Vec};
use evolos_script::{Expression, Program, json::Json};

use crate::{
    LONGEST, Parts, Problem, brackets,
    description::{OwnElement, View},
    json,
    parts::is_name,
    reader::{ABILITIES, Names, Reader, is_word},
    things::{Signature, own_element},
    tidy::tidy,
    view::{values, view},
};

const MOST_ELEMENTS: usize = 64;

/// Parts that work together.
#[derive(Clone, Debug)]
pub struct Checked {
    parts: Parts,
    view: View,
    elements: Vec<OwnElement>,
    program: Program,
}

impl Checked {
    pub fn title(&self) -> &str {
        &self.view.title
    }

    /// The parts as they were checked, with known slips corrected.
    pub fn parts(&self) -> &Parts {
        &self.parts
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn elements(&self) -> &[OwnElement] {
        &self.elements
    }

    pub fn program(&self) -> &Program {
        &self.program
    }
}

/// Parts as they are, before anybody asks what they use.
pub struct Read {
    pub view: Option<Json>,
    pub elements: Vec<Option<Json>>,
    pub program: Option<Program>,
    pub names: Names,
}

/// Corrects what models often write wrong, and reads all parts. The problems
/// are for the model.
pub fn check(parts: &Parts) -> Result<Checked, Vec<Problem>> {
    let whole = |text| Vec::from([Problem::new("", None, text)]);
    if parts.len() > LONGEST {
        let text = format!(
            "The parts are too long. At most {} KiB are possible.",
            LONGEST >> 10
        );
        return Err(whole(text));
    }
    if parts.elements.len() > MOST_ELEMENTS {
        return Err(whole(format!(
            "At most {MOST_ELEMENTS} own elements are possible."
        )));
    }
    let mut parts = Parts {
        view: tidy(&parts.view),
        elements: parts
            .elements
            .iter()
            .map(|(name, text)| (name.clone(), tidy(text)))
            .collect(),
        ..parts.clone()
    };
    let (mut problems, mut hints) = (Vec::new(), Vec::new());
    if Program::read(&parts.processes).is_err() {
        match brackets::missing(&parts.processes) {
            Some((_, Some(whole))) => parts.processes = whole,
            Some((line, None)) => {
                let text = "This `{` is never closed, or a `}` is at the wrong place.";
                problems.push(Problem::new("processes", Some(line), text));
            }
            None => {}
        }
    }
    let read = read(&parts, &mut problems);
    check_names(&read.names, &mut problems);
    // Without the view, nobody knows the values.
    if let Some(program) = read.program.as_ref().filter(|_| read.view.is_some()) {
        let mut reader = Reader::new(&read.names, "processes");
        reader.program(program);
        reader.finish(&mut problems, &mut hints);
    }

    let mut elements = Vec::new();
    let mut uses = Vec::new();
    for (signature, json) in read.names.elements.iter().zip(&read.elements) {
        let mut reader = Reader::new(&read.names, format!("element {}", signature.name));
        reader.is_element = true;
        if let Some(json) = json {
            elements.push(own_element(&mut reader, json, signature));
        }
        uses.push(reader.used_elements.iter().copied().collect::<Vec<_>>());
        reader.finish(&mut problems, &mut hints);
    }
    if let Some(name) = circle(&uses).map(|place| &read.names.elements[place].name) {
        let text = "It contains itself. That never ends.";
        problems.push(Problem::new(format!("element {name}"), None, text));
    }

    let mut description = View::default();
    if let Some(json) = &read.view {
        let mut reader = Reader::new(&read.names, "view");
        description = view(&mut reader, json);
        reader.finish(&mut problems, &mut hints);
    }
    match read.program {
        Some(program) if problems.is_empty() => Ok(Checked {
            parts,
            view: description,
            elements,
            program,
        }),
        _ => {
            problems.extend(hints);
            Err(problems)
        }
    }
}

/// Reads what the parts define.
pub fn read(parts: &Parts, problems: &mut Vec<Problem>) -> Read {
    let mut json = |part: &str, text: &str| match json::read(part, text) {
        Ok(json) => Some(json),
        Err(problem) => {
            problems.push(problem);
            None
        }
    };
    let view = json("view", &parts.view);
    let mut elements = Vec::new();
    let mut signatures = Vec::new();
    for (name, text) in &parts.elements {
        let json = json(&format!("element {name}"), text);
        let signature = json.as_ref().map(|json| Signature::read(name, json));
        signatures.push(signature.unwrap_or_else(|| Signature {
            name: name.clone(),
            ..Signature::default()
        }));
        elements.push(json);
    }
    let program = match Program::read(&parts.processes) {
        Ok(program) => Some(program),
        Err(problem) => {
            let text = json::sentence(&problem.text);
            problems.push(Problem::new("processes", Some(problem.line), text));
            None
        }
    };
    let processes = program.iter().flat_map(Program::parts);
    Read {
        names: Names {
            values: view.as_ref().map(values).unwrap_or_default(),
            processes: processes.map(|part| part.name.clone()).collect(),
            abilities: parts.abilities.clone(),
            elements: signatures,
            is_whole: program.is_some(),
        },
        view,
        elements,
        program,
    }
}

/// Every name can only mean one thing.
fn check_names(names: &Names, problems: &mut Vec<Problem>) {
    for (place, name) in names.values.iter().enumerate() {
        let is_variable = is_word(name)
            && Expression::read(name, &[]).is_ok_and(|expression| {
                expression.is_place() && expression.names() == core::slice::from_ref(name)
            });
        let text = if !is_variable {
            format!("`{name}` cannot be the name of a value.")
        } else if names.values[..place].contains(name) {
            format!("The value `{name}` is there twice.")
        } else if names.processes.contains(name) || ABILITIES.contains(&&**name) {
            format!("`{name}` is a value, and also a process or an ability. Rename one of them.")
        } else {
            continue;
        };
        problems.push(Problem::new("view", None, text));
    }
    for ability in &names.abilities {
        if !ABILITIES.contains(&&**ability) {
            let all = ABILITIES.join(", ");
            let text = format!("There is no ability `{ability}`. There are: {all}.");
            problems.push(Problem::new("abilities", None, text));
        }
    }
    for Signature { name, .. } in &names.elements {
        if !is_name(name) {
            let text = "Use only letters, digits, `_` and `-` in the name.";
            problems.push(Problem::new(format!("element {name}"), None, text));
        }
    }
}

/// An element that contains itself.
fn circle(uses: &[Vec<usize>]) -> Option<usize> {
    fn is_inside(uses: &[Vec<usize>], place: usize, of: usize, seen: &mut Vec<usize>) -> bool {
        uses[of].iter().any(|&next| {
            next == place
                || !seen.contains(&next) && {
                    seen.push(next);
                    is_inside(uses, place, next, seen)
                }
        })
    }
    (0..uses.len()).find(|&place| is_inside(uses, place, place, &mut Vec::new()))
}

impl Reader<'_> {
    /// Looks at the names that functions and constants use.
    fn program(&mut self, program: &Program) {
        for part in program.parts() {
            let names: Vec<String> = part.names.clone();
            self.check_names(part.line, &part.name, &names);
        }
    }
}

#[cfg(test)]
#[path = "check/tests.rs"]
mod tests;
