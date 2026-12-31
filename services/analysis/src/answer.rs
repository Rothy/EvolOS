//! Reads what a model answered. It can be anything, so every text gets a limit
//! and an answer that leads nowhere counts as none.

use alloc::{string::String, vec::Vec};
use evolos_protocol::{AnalysisStep, Effort, Finding, MAX_REMARK, Way};
use serde::Deserialize;

pub const MOST_FINDINGS: usize = 6;
pub const MOST_WAYS: usize = 3;
pub const LONGEST_NAME: usize = 80;
const LONGEST_NOTES: usize = 12 << 10;

#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub name: String,
    pub stays_closed: bool,
    pub say: String,
    pub findings: Vec<Finding>,
    pub step: AnalysisStep,
    pub task: String,
    pub ways: Vec<Way>,
    pub notes: String,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    name: String,
    /// Without it, nobody knows whether the device is safe.
    stays_closed: bool,
    #[serde(default)]
    say: String,
    #[serde(default)]
    findings: Vec<RawFinding>,
    step: RawStep,
    #[serde(default)]
    task: String,
    #[serde(default)]
    ways: Vec<RawWay>,
    #[serde(default)]
    notes: String,
}

#[derive(Deserialize)]
struct RawFinding {
    text: String,
    #[serde(default)]
    confirmed: bool,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawStep {
    Photo,
    Choice,
    Task,
    Question,
    Measure,
    Listen,
    Usb,
    End,
}

#[derive(Deserialize)]
struct RawWay {
    title: String,
    #[serde(default)]
    text: String,
    effort: RawEffort,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawEffort {
    Hour,
    Evening,
    Weekend,
    Project,
}

pub fn read(text: &str) -> Option<Answer> {
    // Some models write a few words around it.
    let object = text.get(text.find('{')?..=text.rfind('}')?)?;
    let raw: Raw = serde_json::from_str(object).ok()?;
    let findings = raw.findings.iter().map(|it| Finding {
        text: line(&it.text, LONGEST_NAME),
        is_confirmed: it.confirmed,
    });
    let findings = findings.filter(|it| !it.text.is_empty());
    let ways = raw.ways.iter().map(|way| Way {
        title: line(&way.title, LONGEST_NAME),
        text: line(&way.text, MAX_REMARK),
        effort: match way.effort {
            RawEffort::Hour => Effort::Hour,
            RawEffort::Evening => Effort::Evening,
            RawEffort::Weekend => Effort::Weekend,
            RawEffort::Project => Effort::Project,
        },
    });
    let ways = ways.filter(|way| !way.title.is_empty());
    let mut answer = Answer {
        name: line(&raw.name, LONGEST_NAME),
        stays_closed: raw.stays_closed,
        say: line(&raw.say, MAX_REMARK),
        findings: findings.take(MOST_FINDINGS).collect(),
        step: match raw.step {
            RawStep::Photo => AnalysisStep::Photo,
            RawStep::Choice => AnalysisStep::Choice,
            RawStep::Task => AnalysisStep::Task,
            RawStep::Question => AnalysisStep::Question,
            RawStep::Measure => AnalysisStep::Measure,
            RawStep::Listen => AnalysisStep::Listen,
            RawStep::Usb => AnalysisStep::Usb,
            RawStep::End => AnalysisStep::End,
        },
        task: line(&raw.task, MAX_REMARK),
        ways: ways.take(MOST_WAYS).collect(),
        notes: cut(raw.notes.trim(), LONGEST_NOTES).into(),
    };
    let leads_on = match answer.step {
        AnalysisStep::Photo | AnalysisStep::Task | AnalysisStep::Question | AnalysisStep::Usb => {
            !answer.task.is_empty()
        }
        // Nobody touches a contact in something dangerous.
        AnalysisStep::Measure | AnalysisStep::Listen => {
            !answer.task.is_empty() && !answer.stays_closed
        }
        AnalysisStep::Choice => !answer.ways.is_empty(),
        _ => !answer.say.is_empty(),
    };
    if answer.step != AnalysisStep::Choice {
        answer.ways.clear();
    }
    leads_on.then_some(answer)
}

/// One line without anything that is not a letter.
pub fn line(text: &str, most: usize) -> String {
    let words: Vec<&str> = text
        .split(|letter: char| letter.is_whitespace() || letter.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    cut(&words.join(" "), most).trim_end().into()
}

fn cut(text: &str, most: usize) -> &str {
    &text[..text.floor_char_boundary(most)]
}
