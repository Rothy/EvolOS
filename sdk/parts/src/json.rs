//! Reads the JSON of models, with the slips they make.

use alloc::{format, string::String};
use evolos_script::json::{self, Json};

use crate::{Problem, tidy::tidy};

/// Reads a part. `text` should come from [`tidy`].
pub fn read(part: &str, text: &str) -> Result<Json, Problem> {
    json::read_kindly(text).map_err(|problem| {
        let line = text.lines().nth(problem.line.saturating_sub(1) as usize);
        let near = near(line.unwrap_or(""), problem.column as usize);
        let text = format!(
            "This is no JSON: {} Near `{near}`.",
            sentence(&problem.text)
        );
        Problem::new(part, Some(problem.line), text)
    })
}

pub fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.into()
    } else {
        format!("{text}.")
    }
}

/// A few letters around a column.
fn near(line: &str, column: usize) -> String {
    let start = column.saturating_sub(25);
    line.chars().skip(start).take(50).collect()
}

/// The same for people: in lines, with room at the left.
pub fn pretty(text: &str) -> String {
    match json::read_kindly(&tidy(text)) {
        Ok(json) => format!("{}\n", json.write(true).trim_end()),
        Err(_) => format!("{}\n", text.trim()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_has_a_line_and_the_place() {
        let problem = read("view", "{\n\"a\": 1,\n\"b\" 2}").unwrap_err();
        assert_eq!((&*problem.part, problem.line), ("view", Some(3)));
        assert!(problem.text.contains("\"b\" 2"), "{problem}");
    }
}
