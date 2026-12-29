//! What stays when the PC is off: everything but the photos, which are on the
//! stick anyway.

use alloc::{string::String, vec::Vec};
use evolos_protocol::{AnalysisState, AnalysisStep, Finding, MAX_REMARK, Way};
use serde::{Deserialize, Serialize};

use crate::{
    Analysis,
    answer::{LONGEST_NAME, MOST_FINDINGS, MOST_WAYS, line},
    question::LONGEST_HISTORY,
};

/// Longer than anything that this cell writes.
pub const LONGEST: usize = 60 << 10;

#[derive(Serialize, Deserialize)]
struct Saved {
    wish: String,
    name: String,
    stays_closed: bool,
    step: AnalysisStep,
    said: String,
    task: String,
    findings: Vec<Finding>,
    ways: Vec<Way>,
    notes: String,
    history: Vec<String>,
    #[serde(default)]
    can_listen: bool,
}

pub fn write(analysis: &Analysis) -> String {
    let mut room = LONGEST_HISTORY;
    let fits = |line: &&String| {
        let is_enough = line.len() < room;
        room = room.saturating_sub(line.len() + 1);
        is_enough
    };
    let count = analysis.history.iter().rev().take_while(fits).count();
    let saved = Saved {
        wish: analysis.wish.clone(),
        name: analysis.state.name.clone(),
        stays_closed: analysis.state.stays_closed,
        step: analysis.state.step,
        said: analysis.said.clone(),
        task: analysis.task.clone(),
        findings: analysis.findings.clone(),
        ways: analysis.ways.clone(),
        notes: analysis.notes.clone(),
        history: analysis.history[analysis.history.len() - count..].into(),
        can_listen: analysis.can_listen,
    };
    serde_json::to_string(&saved).unwrap_or_default()
}

/// `None` if it was not written by this cell, or by one that is too new.
pub fn read(text: &str) -> Option<Analysis> {
    let saved: Saved = serde_json::from_str(text).ok()?;
    let waits_for_nobody = matches!(
        saved.step,
        AnalysisStep::Empty | AnalysisStep::Thinking | AnalysisStep::Failed
    );
    if waits_for_nobody || saved.wish.is_empty() {
        return None;
    }
    // A stick can hold anything, and each text has to fit into a message.
    let findings = saved.findings.into_iter().map(|it| Finding {
        text: line(&it.text, LONGEST_NAME),
        ..it
    });
    let ways = saved.ways.into_iter().map(|way| Way {
        title: line(&way.title, LONGEST_NAME),
        text: line(&way.text, MAX_REMARK),
        ..way
    });
    Some(Analysis {
        state: AnalysisState {
            step: saved.step,
            name: line(&saved.name, MAX_REMARK),
            stays_closed: saved.stays_closed,
            is_looking: false,
        },
        wish: line(&saved.wish, MAX_REMARK),
        said: line(&saved.said, MAX_REMARK),
        task: line(&saved.task, MAX_REMARK),
        findings: findings.take(MOST_FINDINGS).collect(),
        ways: ways.take(MOST_WAYS).collect(),
        notes: saved.notes,
        history: saved.history,
        can_listen: saved.can_listen,
        ..Analysis::default()
    })
}
