//! Finds what somebody wants with one short question after the other. The first one is about
//! the area, such as sound. After it and after the next one, the model is asked whether exactly
//! this is meant. Only two times yes counts.

use super::*;
use evolos_actions::tree::{
    Entry, IS_MEANT, TREE, Then, about_areas, filled, is_meant, may_be_order,
};

/// What the model does with the answer to one of the questions.
#[derive(Debug, PartialEq, Eq)]
pub enum Climbed {
    /// This comes next.
    Read(Vec<u32>),
    /// As a model writes it.
    Call(String),
    /// It is no order, or none that EvolOS knows.
    Nothing,
}

/// Room for the lists to choose from, and for the questions whether something is meant.
pub(super) const SIZES: [usize; 2] = [1024, 512];
const LISTS: usize = 2;
const CHECKS: usize = 3;

/// Longer texts are no orders, and reading them takes time.
const LONGEST: usize = 64;

/// Both checks have to be at least this sure. Chosen with the first sentences of the
/// measurement.
const LEAST: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Area,
    IsArea,
    Entry,
    IsMeant,
    Value,
}

#[derive(Default)]
pub(super) struct Climb {
    /// How the lists and the checks begin. Without them, it does not climb.
    begins: Option<[Vec<u32>; 2]>,
    /// What each of the two places knows.
    known: [Vec<u32>; 2],
    text: String,
    step: Option<Step>,
    area: usize,
    entry: usize,
}

impl Climb {
    /// It does not climb if something would not fit.
    pub fn new(model: &LanguageModel) -> Self {
        let begins = [about_areas().as_str(), IS_MEANT].map(|text| model.instructions(text));
        let mut both = begins.iter().zip(SIZES);
        let fits = both.all(|(begin, size)| begin.len() + 2 * LONGEST <= size);
        Climb {
            begins: fits.then_some(begins),
            ..Climb::default()
        }
    }

    fn entry(&self) -> &'static Entry {
        &TREE[self.area].entries[self.entry]
    }
}

fn same(one: &[u32], other: &[u32]) -> usize {
    let pairs = one.iter().zip(other);
    pairs.take_while(|(one, other)| one == other).count()
}

/// The places of the names, with how likely each is, the likely ones first.
fn likely(logits: &[f32], tokens: &[u32]) -> Vec<(usize, f32)> {
    let own: Vec<f32> = tokens.iter().map(|&it| logits[it as usize]).collect();
    let share = |one: f32| 1.0 / own.iter().map(|it| libm::expf(it - one)).sum::<f32>();
    let mut chosen: Vec<_> = own.iter().map(|&one| share(one)).enumerate().collect();
    chosen.sort_by(|one, other| other.1.total_cmp(&one.1));
    chosen
}

impl LanguageModel<'_> {
    pub(super) fn begin_climb(&mut self, text: &str) -> Option<Vec<u32>> {
        if !may_be_order(text) {
            return None;
        }
        let areas = self.climb.begins.as_ref()?[0].clone();
        let mut question = Vec::new();
        self.encode_question(text, &mut question);
        if question.len() > LONGEST {
            return None;
        }
        self.climb.text = text.into();
        Some(self.ask_at(Step::Area, areas, text))
    }

    /// Reads a little of how the questions begin. Returns whether there was something to do.
    pub(super) fn prepare_climb(&mut self) -> bool {
        let Some(begins) = &self.climb.begins else {
            return false;
        };
        for (index, begin) in begins.iter().enumerate() {
            let known = &mut self.climb.known[index];
            let from = same(known, begin);
            if from < begin.len() {
                let end = begin.len().min(from + BATCH);
                known.truncate(from);
                known.extend(&begin[from..end]);
                let place = &mut self.places[LISTS + index];
                place.pos = from;
                place.prefill_chunk(&begin[from..end]);
                return true;
            }
        }
        false
    }

    /// Turns to the place for this question. Returns what it does not know yet.
    fn ask_at(&mut self, step: Step, mut tokens: Vec<u32>, text: &str) -> Vec<u32> {
        self.encode_question(text, &mut tokens);
        let place = match step {
            Step::Area | Step::Entry | Step::Value => LISTS,
            Step::IsArea | Step::IsMeant => CHECKS,
        };
        let known = &mut self.climb.known[place - LISTS];
        // At least one token has to be read for an answer.
        let from = same(known, &tokens).min(tokens.len() - 1);
        let fresh = tokens[from..].to_vec();
        // Whoever stops in the middle has not read all of it. What was read stays right.
        tokens.truncate(from);
        *known = tokens;
        self.at = place;
        self.places[place].pos = from;
        self.climb.step = Some(step);
        fresh
    }

    /// What was read belongs to what the place knows.
    pub(super) fn remember_climb(&mut self, tokens: &[u32]) {
        if let Some(index) = self.at.checked_sub(LISTS) {
            self.climb.known[index].extend(tokens);
        }
    }

    fn check(&mut self, step: Step, does: &str) -> Climbed {
        let begin = self.climb.begins.as_ref().map(|begins| begins[1].clone());
        let text = is_meant(&self.climb.text, does);
        begin.map_or(Climbed::Nothing, |begin| {
            Climbed::Read(self.ask_at(step, begin, &text))
        })
    }

    fn choose_from(&mut self, step: Step, about: &str) -> Climbed {
        let (begin, text) = (self.instructions(about), self.climb.text.clone());
        Climbed::Read(self.ask_at(step, begin, &text))
    }

    /// The names were chosen so that the first token of each decides.
    fn chosen(&mut self, names: impl Iterator<Item = &'static str>) -> usize {
        let tokens: Vec<u32> = names.map(|name| self.first_token(name)).collect();
        let chosen = likely(self.places[self.at].logits(), &tokens);
        chosen.first().map_or(0, |one| one.0)
    }

    pub(super) fn first_token(&self, name: &str) -> u32 {
        let mut tokens = Vec::new();
        self.tokenizer.encode_text(name, &mut tokens);
        tokens.first().copied().unwrap_or_default()
    }

    /// How sure the model is that the answer is yes.
    fn sureness(&mut self) -> f32 {
        let tokens = ["yes", "no"].map(|name| self.first_token(name));
        let all = likely(self.places[self.at].logits(), &tokens);
        let yes = all.iter().find(|one| one.0 == 0);
        yes.map_or(0.0, |one| one.1)
    }

    fn call(&self, call: &str) -> Climbed {
        filled(call, &self.climb.text).map_or(Climbed::Nothing, Climbed::Call)
    }

    pub(super) fn go_on_climbing(&mut self) -> Climbed {
        match self.climb.step.take() {
            None => Climbed::Nothing,
            Some(Step::Area) => {
                self.climb.area = self.chosen(TREE.iter().map(|one| one.name));
                self.check(Step::IsArea, TREE[self.climb.area].does)
            }
            Some(Step::IsArea | Step::IsMeant) if self.sureness() < LEAST => Climbed::Nothing,
            Some(Step::IsArea) => {
                let area = &TREE[self.climb.area];
                self.choose_from(Step::Entry, &area.question())
            }
            Some(Step::Entry) => {
                let entries = TREE[self.climb.area].entries;
                self.climb.entry = self.chosen(entries.iter().map(|one| one.name));
                self.check(Step::IsMeant, self.climb.entry().does())
            }
            Some(Step::IsMeant) => {
                let entry = self.climb.entry();
                match &entry.then {
                    Then::Talk => Climbed::Nothing,
                    Then::Call(call) => self.call(call),
                    Then::Values(_) => {
                        self.choose_from(Step::Value, &entry.question().unwrap_or_default())
                    }
                }
            }
            Some(Step::Value) => {
                let Then::Values(values) = &self.climb.entry().then else {
                    return Climbed::Nothing;
                };
                let place = self.chosen(values.iter().map(|one| one.name));
                self.call(values[place].call)
            }
        }
    }
}
