//! What a model does in an open view, one step after the other. The view runs
//! in its own cell, so every answer can be late, wrong or missing.

use alloc::{format, string::String, vec, vec::Vec};
use core::time::Duration;
use evolos_actions::Step;
use evolos_protocol::ViewKind;

use super::sight::CLOSED;
use crate::{app::App, hosted::Hosted, kept::one_line, wish};

/// More steps than this are counted instead of told.
const MOST_TOLD: usize = 4;
/// For one step.
const LONGEST: Duration = Duration::from_secs(3);

const USING: &str = "Using this view.";
const READ_ONLY: &str = "This view can only be read, so nothing was done.";
const SILENT: &str = "This view does not answer.";

pub(crate) struct Steps {
    /// The number of the view.
    view: u32,
    left: vec::IntoIter<Step>,
    done: Vec<String>,
    since: Duration,
    /// The message that says what was done, and the question before it.
    message: usize,
    asked: String,
}

impl App {
    pub(super) fn use_view(&mut self, steps: Vec<Step>) {
        let view = self.open.last().map(|open| &open.content);
        let problem = match view {
            Some(view) if view.kind != ViewKind::Made => Some(READ_ONLY),
            Some(view) if !view.is_over() => None,
            _ => Some(CLOSED),
        };
        self.steps = Some(Steps {
            view: view.map_or(0, |view| view.serial),
            left: steps.into_iter(),
            done: Vec::new(),
            since: self.now,
            message: self.messages.len().saturating_sub(1),
            asked: self.asked.clone(),
        });
        if let Some(message) = self.messages.last_mut() {
            message.text = USING.into();
        }
        match problem {
            Some(problem) => self.end_steps(Some(problem.into())),
            None => self.next_step(),
        }
    }

    fn next_step(&mut self) {
        let Some(steps) = &mut self.steps else {
            return;
        };
        let Some(step) = steps.left.next() else {
            return self.end_steps(None);
        };
        steps.since = self.now;
        let mut views = self.open.iter_mut().map(|open| &mut open.content);
        match views.find(|view| view.serial == steps.view && !view.is_over()) {
            Some(view) => view.use_element(&step.element, step.value.as_deref()),
            None => self.end_steps(Some(CLOSED.into())),
        }
    }

    /// The view says what came out of a step.
    pub(crate) fn step_done(&mut self, serial: u32, is_done: bool, text: &str) {
        let Some(steps) = self.steps.as_mut().filter(|it| it.view == serial) else {
            return;
        };
        let text = one_line(text);
        if is_done {
            steps.done.push(text);
            self.next_step();
        } else {
            self.end_steps(Some(text));
        }
    }

    pub(crate) fn watch_steps(&mut self) {
        let Some(steps) = &self.steps else {
            return;
        };
        let is_there = |view: &Hosted| view.serial == steps.view && !view.is_over();
        if !self.open.iter().any(|open| is_there(&open.content)) {
            self.end_steps(Some(CLOSED.into()));
        } else if self.now.saturating_sub(steps.since) > LONGEST {
            self.end_steps(Some(SILENT.into()));
        }
    }

    pub(crate) fn rest_of_steps(&self) -> Option<Duration> {
        let end = self.steps.as_ref()?.since + LONGEST + Duration::from_millis(1);
        Some(end.saturating_sub(self.now))
    }

    fn end_steps(&mut self, problem: Option<String>) {
        let Some(Steps {
            mut done,
            message,
            asked,
            ..
        }) = self.steps.take()
        else {
            return;
        };
        if done.len() > MOST_TOLD {
            done = [format!("Did {} steps in this view.", done.len())].into();
        }
        done.extend(problem);
        let text = done.join(" ");
        self.did = Some(wish::did(&asked, &text));
        let message = self.messages.get_mut(message);
        if let Some(message) = message.filter(|message| message.text == USING) {
            message.text = text;
        }
    }
}
