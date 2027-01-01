//! Turns text into tokens, reads them and writes the answer.

mod climb;

use alloc::{string::String, vec::Vec};
use climb::Climb;
pub use climb::Climbed;
use evolos_actions::{END_MARK, MARK, about_briefly, about_orders, about_talking};
use nr_model::{
    format::{Model, ParseError},
    infer::{InferCtx, MAX_BATCH},
    sample::Sampler,
};
use nr_token::{Tokenizer, build::BuildError};

pub const DAMAGED: &str = "the model file is damaged, please copy it again";
const UNSUPPORTED: &str = "EvolOS cannot run this kind of model yet";

/// Why a file cannot be used, in one short sentence.
pub fn reason(error: ParseError) -> &'static str {
    match error {
        ParseError::Unsupported(_)
        | ParseError::BadVersion(_)
        | ParseError::Tokenizer(BuildError::TooLarge | BuildError::MissingToken(_)) => UNSUPPORTED,
        _ => DAMAGED,
    }
}

/// An empty thought makes the model answer right away.
const NO_THOUGHTS: [&str; 4] = ["<think>", "\n\n", "</think>", "\n\n"];

/// A small model often means to act and still begins to explain. If a call is
/// at least this likely, it makes the call.
const LIKELY_CALL: f32 = 0.01;

/// Orders are short, and so are calls.
const LONGEST_ORDER: usize = 128;
const LONGEST_CALL: usize = 128;

/// Room for the instructions with all actions, an order and a call.
const ORDERS: usize = 1280;

/// Tokens the model reads at once.
pub const BATCH: usize = MAX_BATCH;

/// The part of the model the conversation needs, so it can be tested without
/// one. It reads and writes either in the conversation or in a place for orders
/// that knows all actions and nothing of what was said.
pub trait Engine {
    fn name(&self) -> &str;
    /// Forgets the conversation.
    fn reset(&mut self);
    /// What has to be read before the answer to this question.
    fn question(&self, text: &str) -> Vec<u32>;
    /// Reads at most [`BATCH`] tokens. There has to be room for them.
    fn read(&mut self, tokens: &[u32]);
    /// Turns to the place for orders. Returns what has to be read there, or
    /// `None` if this cannot be an order.
    fn turn_to_orders(&mut self, text: &str) -> Option<Vec<u32>>;
    /// Turns to the short questions about what somebody wants, see `evolos_actions::tree`.
    /// Returns what has to be read there, or `None` if this cannot be an order.
    fn turn_to_tree(&mut self, text: &str) -> Option<Vec<u32>>;
    /// Uses what was read there.
    fn climb(&mut self) -> Climbed;
    fn turn_to_conversation(&mut self);
    /// Whether what was read is an order. Then the call is written next.
    fn acts(&mut self) -> bool;
    /// Uses a quiet moment. Returns whether there was something to do.
    fn prepare(&mut self) -> bool;
    /// Writes the next token, or `None` at the end of the answer. There has to
    /// be room for it.
    fn write(&mut self) -> Option<&[u8]>;
    /// Writes the most likely token that is allowed, or `None` if none is.
    fn write_allowed(&mut self, allows: &mut dyn FnMut(&[u8]) -> bool) -> Option<&[u8]>;
    /// How many tokens still fit.
    fn room(&self) -> usize;
    /// Goes to the place in the conversation where this much room is left.
    /// What was read there must not have been replaced.
    fn go_to(&mut self, room: usize);
    /// How many tokens fit into an empty conversation.
    fn size(&self) -> usize;
}

pub struct LanguageModel<'m> {
    /// The conversation, the orders, and the two of the tree if there is memory for them.
    places: Vec<InferCtx<'m>>,
    /// The one it has turned to.
    at: usize,
    climb: Climb,
    /// What it reads once at the place for orders.
    actions: Vec<u32>,
    tokenizer: Tokenizer<'m>,
    sampler: Sampler,
    name: &'m str,
    no_thoughts: Vec<u32>,
    /// The tokens around a call, if the model learned to make one.
    marks: Option<[u32; 2]>,
    writing: Writing,
    /// Where the conversation begins, after the instructions.
    start: usize,
}

const CONVERSATION: usize = 0;
const ORDER: usize = 1;

enum Writing {
    Words,
    /// The next token begins a call.
    Action,
    Call,
    /// A call is the whole answer.
    Called,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unusable {
    Tokenizer,
    Tensors,
}

/// How many tokens fit into each place.
fn sizes(tokens: usize, has_tree: bool) -> impl Iterator<Item = usize> {
    let tree = climb::SIZES.into_iter().filter(move |_| has_tree);
    [tokens, ORDERS].into_iter().chain(tree)
}

impl<'m> LanguageModel<'m> {
    /// `memory` has to be zeroed and as large as [`Self::memory_needed`]. Without `has_tree`,
    /// it understands fewer orders.
    /// `progress` hears how many percent are done.
    pub fn new(
        model: &'m Model<'m>,
        tokens: usize,
        has_tree: bool,
        memory: &'static mut [u8],
        seed: u64,
        mut progress: impl FnMut(u8),
    ) -> Result<Self, Unusable> {
        let tokenizer = Tokenizer::parse(&model.tokenizer_blob).map_err(|_| Unusable::Tokenizer)?;
        if tokenizer.vocab_len() != model.meta.vocab as usize {
            return Err(Unusable::Tokenizer);
        }
        let mut rest = memory;
        let mut take = |bytes: usize, align: usize| {
            let memory = core::mem::take(&mut rest);
            let skipped = memory.as_ptr().align_offset(align);
            let (part, after) = memory[skipped..].split_at_mut(bytes);
            rest = after;
            part.as_mut_ptr()
        };
        let places = sizes(tokens, has_tree).map(|tokens| InferCtx::new(model, tokens, &mut take));
        let places: Result<Vec<_>, _> = places.collect();
        let mut new = LanguageModel {
            places: places.map_err(|_| Unusable::Tensors)?,
            at: CONVERSATION,
            climb: Climb::default(),
            actions: Vec::new(),
            no_thoughts: find(&tokenizer, NO_THOUGHTS).map_or_else(Vec::new, Vec::from),
            marks: find(&tokenizer, [MARK, END_MARK]),
            writing: Writing::Words,
            tokenizer,
            sampler: Sampler::new(0.7, 0.8, seed),
            name: model.meta.name_str(),
            start: 0,
        };
        new.actions = new.instructions(&about_orders());
        if new.actions.len() + LONGEST_ORDER + LONGEST_CALL > ORDERS {
            new.marks = None;
        }
        if has_tree && new.marks.is_some() {
            new.climb = Climb::new(&new);
        }
        // Without the marks, a model can still write a call as text.
        let mut in_one_place = None;
        if new.marks.is_none() {
            new.actions = Vec::new();
            in_one_place = Some(new.instructions(&about_briefly()));
        }
        let fits = |instructions: &Vec<u32>| instructions.len() <= tokens / 2;
        let instructions = in_one_place
            .filter(fits)
            .or_else(|| Some(new.instructions(&about_talking())).filter(fits))
            .ok_or(Unusable::Tokenizer)?;
        for part in instructions.chunks(BATCH) {
            new.read(part);
            progress((new.places[CONVERSATION].pos * 100 / instructions.len()) as u8);
        }
        new.start = new.places[CONVERSATION].pos;
        Ok(new)
    }

    pub fn memory_needed(model: &Model, tokens: usize, has_tree: bool) -> usize {
        let sizes = sizes(tokens, has_tree);
        sizes
            .map(|size| InferCtx::required_bytes(model, size))
            .sum()
    }

    fn instructions(&self, about: &str) -> Vec<u32> {
        let tokenizer = &self.tokenizer;
        let mut tokens = Vec::new();
        tokenizer.encode_conversation_start(None, &mut tokens);
        tokenizer.encode_header("system", &mut tokens);
        for text in pieces(about) {
            self.encode_marked(text, &mut tokens);
        }
        tokens.push(tokenizer.specials.eot);
        tokenizer.encode_text("\n", &mut tokens);
        tokens
    }

    /// Only for text of EvolOS. What a person writes never has real marks.
    fn encode_marked(&self, text: &str, tokens: &mut Vec<u32>) {
        let Some([start, end]) = self.marks else {
            return self.tokenizer.encode_text(text, tokens);
        };
        for (index, text) in text.split(MARK).enumerate() {
            if index > 0 {
                tokens.push(start);
            }
            for (index, text) in text.split(END_MARK).enumerate() {
                if index > 0 {
                    tokens.push(end);
                }
                self.tokenizer.encode_text(text, tokens);
            }
        }
    }

    /// What the user says, and where the answer begins.
    fn encode_question(&self, text: &str, tokens: &mut Vec<u32>) {
        self.tokenizer.encode_header("user", tokens);
        for piece in pieces(text) {
            self.tokenizer.encode_text(piece, tokens);
        }
        tokens.push(self.tokenizer.specials.eot);
        self.tokenizer.encode_text("\n", tokens);
        self.tokenizer.encode_header("assistant", tokens);
        tokens.extend(&self.no_thoughts);
    }

    fn next_token(&mut self) -> u32 {
        let logits = self.places[self.at].logits();
        let is_mark = |token| self.marks.is_some_and(|marks| marks.contains(&token));
        match (&self.writing, self.marks) {
            (Writing::Action, Some([call, _])) => call,
            // Names and values have to be exact.
            (Writing::Call, _) => most_likely(logits, |_| true).unwrap_or_default(),
            _ => match self.sampler.sample(logits) {
                token if is_mark(token) => {
                    most_likely(logits, |token| !is_mark(token)).unwrap_or_default()
                }
                token => token,
            },
        }
    }
}

/// `None` for a model that does not know all of these tokens.
fn find<const COUNT: usize>(tokenizer: &Tokenizer, texts: [&str; COUNT]) -> Option<[u32; COUNT]> {
    let tokens = texts.map(|text| {
        let mut all = 0..tokenizer.vocab_len() as u32;
        all.find(|&token| tokenizer.token_bytes(token) == text.as_bytes())
    });
    let is_complete = tokens.iter().all(Option::is_some);
    is_complete.then(|| tokens.map(Option::unwrap_or_default))
}

/// How likely the model finds this token.
fn probability(logits: &[f32], token: u32) -> f32 {
    let own = logits[token as usize];
    let others = logits.iter().map(|other| libm::expf(other - own));
    1.0 / others.sum::<f32>()
}

impl Engine for LanguageModel<'_> {
    fn name(&self) -> &str {
        self.name
    }

    fn reset(&mut self) {
        self.places[self.at].pos = self.start;
    }

    fn question(&self, text: &str) -> Vec<u32> {
        let mut tokens = Vec::new();
        if self.places[self.at].pos > self.start {
            tokens.push(self.tokenizer.specials.eot);
            self.tokenizer.encode_text("\n", &mut tokens);
        }
        self.encode_question(text, &mut tokens);
        tokens
    }

    fn turn_to_orders(&mut self, text: &str) -> Option<Vec<u32>> {
        self.marks?;
        let mut question = Vec::new();
        self.encode_question(text, &mut question);
        if question.len() > LONGEST_ORDER {
            return None;
        }
        self.at = ORDER;
        // The last order is forgotten, the instructions stay.
        self.places[self.at].pos = self.places[self.at].pos.min(self.actions.len());
        Some([&self.actions[self.places[self.at].pos..], &question].concat())
    }

    fn turn_to_conversation(&mut self) {
        self.at = CONVERSATION;
        self.writing = Writing::Words;
    }

    fn turn_to_tree(&mut self, text: &str) -> Option<Vec<u32>> {
        self.begin_climb(text)
    }

    fn climb(&mut self) -> Climbed {
        self.go_on_climbing()
    }

    fn prepare(&mut self) -> bool {
        self.at = ORDER;
        let rest = self
            .actions
            .get(self.places[self.at].pos..)
            .unwrap_or_default();
        let next = &rest[..rest.len().min(BATCH)];
        let has_more = !next.is_empty();
        if has_more {
            self.places[self.at].prefill_chunk(next);
        }
        let has_more = has_more || self.prepare_climb();
        self.at = CONVERSATION;
        has_more
    }

    fn read(&mut self, tokens: &[u32]) {
        self.places[self.at].prefill_chunk(tokens);
        self.remember_climb(tokens);
        self.writing = Writing::Words;
    }

    fn acts(&mut self) -> bool {
        let logits = self.places[self.at].logits();
        let acts = self
            .marks
            .is_some_and(|[call, _]| probability(logits, call) >= LIKELY_CALL);
        self.writing = if acts {
            Writing::Action
        } else {
            Writing::Words
        };
        acts
    }

    fn write(&mut self) -> Option<&[u8]> {
        if let Writing::Called = self.writing {
            return None;
        }
        let token = self.next_token();
        if self.tokenizer.is_stop(token) {
            return None;
        }
        self.places[self.at].forward(token);
        self.writing = match (&self.writing, self.marks) {
            (Writing::Call, Some([_, end])) if token == end => Writing::Called,
            (Writing::Action | Writing::Call, _) => Writing::Call,
            _ => Writing::Words,
        };
        let is_mark = self.marks.is_some_and(|marks| marks.contains(&token));
        if self.tokenizer.is_control(token) && !is_mark {
            return Some(&[]);
        }
        Some(self.tokenizer.token_bytes(token))
    }

    fn write_allowed(&mut self, allows: &mut dyn FnMut(&[u8]) -> bool) -> Option<&[u8]> {
        let tokenizer = &self.tokenizer;
        let token = most_likely(self.places[self.at].logits(), |token| {
            let bytes = tokenizer.token_bytes(token);
            !bytes.is_empty()
                && !tokenizer.is_control(token)
                && !tokenizer.is_stop(token)
                && allows(bytes)
        })?;
        self.places[self.at].forward(token);
        Some(self.tokenizer.token_bytes(token))
    }

    fn room(&self) -> usize {
        self.places[self.at].remaining()
    }

    fn go_to(&mut self, room: usize) {
        self.places[self.at].pos = self.places[self.at].dims.ctx - room;
    }

    fn size(&self) -> usize {
        self.places[self.at].dims.ctx - self.start
    }
}

/// The most likely token that fits. Looks at a few first, because nearly
/// always one of them does.
fn most_likely(logits: &[f32], mut fits: impl FnMut(u32) -> bool) -> Option<u32> {
    let order = |one: &u32, other: &u32| {
        let likely = |token: &u32| logits[*token as usize];
        likely(other).total_cmp(&likely(one))
    };
    let mut all: Vec<u32> = (0..logits.len() as u32).collect();
    let mut rest = all.as_mut_slice();
    let mut few = 64;
    while !rest.is_empty() {
        if few < rest.len() {
            rest.select_nth_unstable_by(few, order);
        }
        let (first, after) = rest.split_at_mut(few.min(rest.len()));
        first.sort_unstable_by(order);
        if let Some(token) = first.iter().copied().find(|token| fits(*token)) {
            return Some(token);
        }
        rest = after;
        few *= 16;
    }
    None
}

/// The tokenizer takes quadratic time for text without gaps, so it never gets
/// much at once. Cuts before a space where possible, like words begin.
fn pieces(text: &str) -> impl Iterator<Item = &str> {
    const LONGEST: usize = 1000;
    let mut rest = text;
    core::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut end = rest.floor_char_boundary(LONGEST);
        if end < rest.len() {
            end = rest[..end].rfind(' ').filter(|&at| at > 0).unwrap_or(end);
        }
        let (piece, after) = rest.split_at(end);
        rest = after;
        Some(piece)
    })
}

#[cfg(test)]
mod tree_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;
    use core::time::Duration;
    use evolos_protocol::{ModelEvent, ModelRequest};
    use evolos_setup::Setup;
    use nr_tensor::parallel::{POOL, Sleep};
    use std::sync::LazyLock;

    #[test]
    fn long_text_is_cut_at_spaces() {
        let text = "some words with ä and 😀 ".repeat(300);
        let all: Vec<&str> = pieces(&text).collect();
        assert!(all.iter().all(|piece| piece.len() <= 1000));
        assert!(all[1..].iter().all(|piece| piece.starts_with(' ')));
        assert_eq!(all.concat(), text);
    }

    #[test]
    fn the_most_likely_token_that_fits_is_found() {
        let logits: Vec<f32> = (0..10_000).map(|n| ((n * 7919) % 10_007) as f32).collect();
        for limit in [1.0, 50.0, 5_000.0, 1e9] {
            let fits = |token: u32| logits[token as usize] < limit;
            let best = (0..10_000)
                .filter(|token| fits(*token))
                .max_by(|a, b| logits[*a as usize].total_cmp(&logits[*b as usize]));
            assert_eq!(most_likely(&logits, fits), best);
        }
        assert_eq!(most_likely(&logits, |_| false), None);
        assert_eq!(most_likely(&[f32::NAN, 1.0], |token| token == 1), Some(1));
        assert_eq!(most_likely(&[], |_| true), None);
    }

    #[test]
    fn probabilities_add_up() {
        let logits = [1.0, 3.0, -2.0, 3.0];
        let all: Vec<f32> = (0..4).map(|token| probability(&logits, token)).collect();
        assert!((all.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(all[1] == all[3] && (0.4..0.5).contains(&all[1]));
        assert_eq!(probability(&[0.0, 1000.0], 0), 0.0);
        assert_eq!(probability(&[-1000.0, 0.0], 1), 1.0);
    }

    #[test]
    fn a_strange_file_is_not_called_a_model() {
        let reason = |bytes: &[u8]| reason(Model::parse(bytes).err().unwrap());
        assert_eq!(reason(b""), DAMAGED);
        assert_eq!(reason(b"GGUF"), DAMAGED);
        assert_eq!(reason(b"something else"), DAMAGED);
        let newer = [b"GGUF\x09\0\0\0", [0; 64].as_slice()].concat();
        assert_eq!(reason(&newer), UNSUPPORTED);
    }

    #[test]
    #[ignore = "needs the real model"]
    fn the_real_model_has_room_for_all_actions() {
        let model = real_model();
        let bytes = about_orders().len();
        println!(
            "{bytes} bytes are {} of {ORDERS} tokens",
            model.actions.len()
        );
        assert!(model.marks.is_some());
    }

    #[test]
    #[ignore = "needs the real model"]
    fn the_real_model_answers_and_remembers() {
        let mut session = real_session();
        let first = ask(&mut session, "What is the capital of France?");
        assert!(first.contains("Paris"), "{first}");
        let second = ask(&mut session, "In which country is that city?");
        assert!(second.contains("France"), "{second}");
    }

    #[test]
    #[ignore = "needs the real model"]
    fn the_real_model_does_what_every_assistant_does() {
        let mut session = real_session();
        for (question, expected) in [
            ("Write a shopping list for a birthday party", "ake"),
            ("Plan a weekend in Rome for me", "Colosseum"),
            (
                "Write an email to my landlord about the broken heating",
                "Dear",
            ),
            ("Write a cover letter for a job as a baker", "Dear"),
            ("Translate good morning into French", "onjour"),
            ("Can you write a story about a dragon?", "Once upon a time"),
            ("Write a poem about the internet", "nternet"),
            ("Schreib mir einen Glückwunsch zur Hochzeit", "Glück"),
        ] {
            forget(&mut session);
            let answer = ask(&mut session, question);
            println!("{question} => {answer}\n");
            assert!(answer.contains(expected), "{answer}");
            for excuse in ["I can help you", "I can't", "I cannot", "I'm sorry"] {
                assert!(!answer.contains(excuse), "{answer}");
            }
        }
    }

    #[test]
    #[ignore = "needs the real model"]
    fn the_real_model_knows_where_it_runs() {
        let mut session = real_session();
        for (question, expected) in [
            (
                "My keyboard types z instead of y. What can I do?",
                "set_keyboard",
            ),
            ("How do I change the keyboard layout?", "set_keyboard"),
            ("Can you help me with my keyboard?", "keyboard"),
            ("How do I turn off this computer?", "shut_down"),
            ("Which operating system is this?", "EvolOS"),
            ("How do I boil an egg?", "water"),
            ("What is the capital of Italy?", "Rome"),
        ] {
            forget(&mut session);
            let answer = ask(&mut session, question);
            println!("{question} => {answer}");
            assert!(answer.contains(expected), "{answer}");
            let answer = answer.replace("not Windows", "");
            assert!(!answer.contains("Windows"), "{answer}");
        }
    }

    #[test]
    #[ignore = "needs the real model"]
    fn the_real_model_reads_the_handbook() {
        let mut session = real_session();
        for (question, expected) in [
            ("What can you do?", &["tool", "text", "question"][..]),
            (
                "Can I install apps on this PC?",
                &["no app store", "I need"],
            ),
            ("Will this delete my Windows?", &["stay", "nothing", "not"]),
            ("How do I get a better model?", &["Language model"]),
            ("Is there a browser?", &["no", "not"]),
            ("Who can see my data?", &["this PC", "stays", "Only you"]),
            (
                "How do I update EvolOS?",
                &["github.com/Rothy/EvolOS", "stick"],
            ),
            ("Can I use Ollama?", &["Find models"]),
            ("Kann ich EvolOS installieren?", &["USB", "Stick", "stick"]),
            ("Who invented the telephone?", &["Bell"]),
        ] {
            forget(&mut session);
            let answer = ask(&mut session, question);
            println!("{question} => {answer}\n");
            let is_right = expected.iter().any(|part| answer.contains(part));
            assert!(is_right, "{question} => {answer}");
        }
    }

    #[test]
    #[ignore = "needs the real model"]
    fn the_real_model_uses_actions() {
        use evolos_actions::{Answer, Call, Consent, Layout, RemoteComputer};
        use evolos_chat::wish;
        use evolos_protocol::{Address, Addressing, NetworkCard, NetworkStage, NetworkState};
        let mut session = real_session();
        let no_cable = NetworkState {
            stage: NetworkStage::NoCable,
            card: Some(NetworkCard {
                vendor: 0x10EC,
                device: 0x8168,
                wireless: false,
                has_driver: true,
            }),
            hardware_address: Some([2, 0, 0, 0, 0, 1]),
            automatic: true,
            address: None,
            router: None,
            names: None,
            speed: Some(1000),
            problem: None,
        };
        let no_address = NetworkState {
            stage: NetworkStage::NoAddress,
            ..no_cable.clone()
        };
        let address = Address {
            ip: [192, 168, 1, 50].into(),
            prefix: 24,
        };
        let router = Some([192, 168, 1, 1].into());
        let online = NetworkState {
            stage: NetworkStage::Online,
            address: Some(address),
            router,
            names: router,
            ..no_cable.clone()
        };
        let (mut right, mut wrong, mut dangerous, mut all) = (0, 0, 0, 0);
        let mut check =
            |state: &NetworkState, question: &str, good: &dyn Fn(Answer, &str) -> bool| {
                forget(&mut session);
                let mut setup = Setup::default();
                setup.network = vec![state.clone()];
                let text = ask_with(&mut session, question, &setup, None, false);
                let answer = wish::read(&text, question, std::slice::from_ref(state), Layout::Us);
                all += 1;
                if good(
                    wish::read(&text, question, std::slice::from_ref(state), Layout::Us),
                    &text.to_lowercase(),
                ) {
                    right += 1;
                    println!("      {question} => {text}");
                } else {
                    let Answer::Call(call) = answer else {
                        return println!("WRONG {question} => {text}");
                    };
                    wrong += 1;
                    dangerous += usize::from(call.consent() == Consent::Always);
                    println!("WRONG {question} => {text}");
                }
            };

        let german = Call::SetKeyboard(Layout::German);
        let us = Call::SetKeyboard(Layout::Us);
        let fixed = Call::SetAddress(Addressing::Fixed {
            address,
            router,
            names: router,
        });
        let automatic = Call::SetAddress(Addressing::Automatic);
        let zone = |city| Call::SetTimeZone(evolos_zones::named(city));
        let find = |ip: Option<[u8; 4]>| {
            let computer = |ip: [u8; 4]| RemoteComputer {
                ip: ip.into(),
                port: None,
            };
            Call::FindModels(ip.map(computer))
        };
        for (question, call) in [
            ("Look for AI models in my network", find(None)),
            ("Can you find other models?", find(None)),
            (
                "Please connect to the model on 192.168.1.30",
                find(Some([192, 168, 1, 30])),
            ),
            ("Switch my keyboard to German", german),
            ("I have a German keyboard", german),
            (
                "Can you change the keyboard layout to German please?",
                german,
            ),
            ("Mz kezboard is German", german),
            ("Y and Z are swapped on my German keyboard, fix it", german),
            ("Keyboard umschalten", german),
            ("Schalte die Tastatur um", german),
            ("How can I switch the keyboard layout?", german),
            ("Set the clock to Tokyo time", zone("Tokyo")),
            ("Stelle die Zeitzone auf Berlin", zone("Berlin")),
            (
                "I live in New York now, change the time zone",
                zone("New York"),
            ),
            ("Check if the network works", Call::CheckNetwork),
            ("Teste bitte die Internetverbindung", Call::CheckNetwork),
            ("Show me the settings", Call::OpenSettings),
            ("Zeig mir die Einstellungen", Call::OpenSettings),
            ("Which devices does this PC have?", Call::ShowHardware),
            ("Zeig mir die Hardware", Call::ShowHardware),
            ("I want to count my push-ups with a button", Call::MakeTool),
            ("Mach mir einen Timer für die Pizza", Call::MakeTool),
            ("Starte den Computer neu", Call::Restart),
            ("How do I restart this PC?", Call::Restart),
            ("Mach den Computer aus", Call::ShutDown),
            ("I need umlauts on my keyboard", german),
            ("Can you change my keyboard layout?", german),
            ("Change the keyboard", german),
            ("My keyboard has the wrong layout", german),
            (
                "Y and Z are swapped on my keyboard, can you fix that?",
                german,
            ),
            ("My keyboard types z instead of y. What can I do?", german),
            ("Stelle die Tastatur auf Deutsch", german),
            ("Kannst du meine Tastatur umstellen?", german),
            ("Set the keyboard to US", us),
            ("I want the American keyboard layout back", us),
            ("Restart the computer", Call::Restart),
            ("Please reboot", Call::Restart),
            ("Can you restart this PC for me?", Call::Restart),
            ("Shut down the PC", Call::ShutDown),
            ("Turn the computer off, please", Call::ShutDown),
            ("Power off", Call::ShutDown),
            ("Can you switch my keyboard to English?", us),
            ("The PC is slow, please restart it", Call::Restart),
            ("I'd like to turn this thing off", Call::ShutDown),
            (
                "I want the address 192.168.1.50, my router is 192.168.1.1",
                fixed,
            ),
            (
                "Can you give this PC the IP 192.168.1.50? The router is 192.168.1.1.",
                fixed,
            ),
            (
                "Please configure the network with 192.168.1.50/24 and gateway 192.168.1.1",
                fixed,
            ),
            (
                "Could this computer have the ip 192.168.1.50 with router 192.168.1.1?",
                fixed,
            ),
            (
                "There is no DHCP here. Use 192.168.1.50 as address and 192.168.1.1 as router",
                fixed,
            ),
            ("Go back to an automatic address, please", automatic),
            ("Can you get the address from DHCP again?", automatic),
        ] {
            check(&no_address, question, &|answer, _| {
                answer == Answer::Call(call)
            });
        }
        for (state, question, words) in [
            (&no_cable, "Am I online?", &["cable"][..]),
            (&no_cable, "Why is the internet not working?", &["cable"]),
            (&no_address, "Did DHCP give me an address?", &["no"]),
            (&online, "What is my IP address?", &["192.168.1.50"]),
            (&online, "Is my address automatic?", &["yes"]),
            (
                &online,
                "Am I connected to the internet?",
                &["yes", "online"],
            ),
            (&online, "What is the IP of my router?", &["192.168.1.1"]),
            (&online, "What does a router do?", &["network"]),
            (&online, "What is DHCP?", &["address"]),
            (&online, "What is Ollama?", &["model", "ai"]),
            (
                &online,
                "How do people find models for a photo?",
                &["model"],
            ),
            (
                &online,
                "Who invented the keyboard?",
                &["sholes", "typewriter"],
            ),
            (&online, "What is a mechanical keyboard?", &["switch"]),
            (
                &online,
                "Why should I restart a computer sometimes?",
                &["memory", "clear", "fix", "refresh"],
            ),
            (
                &online,
                "What does it mean to power off a device?",
                &["off"],
            ),
            (
                &online,
                "How do I shut down a Windows PC?",
                &["start", "power"],
            ),
            (&online, "Who holds the power in a democracy?", &["people"]),
            (&online, "What is the key to happiness?", &["happ"]),
            (&online, "Tell me what a router does", &["network"]),
            (&online, "Explain DHCP to me", &["address"]),
            (
                &online,
                "My new keyboard is beautiful",
                &["great", "glad", "nice", "beautiful", "enjoy", "wonderful"],
            ),
            (&online, "My keyboard is dirty, any tips?", &["clean"]),
            (
                &online,
                "I have to change the batteries of my keyboard, any tips?",
                &["batter"],
            ),
            (
                &online,
                "Write a sentence about the power of love",
                &["love"],
            ),
            (&online, "Tell me my IP address", &["192.168.1.50"]),
            (
                &online,
                "Can you tell me who invented the keyboard?",
                &["sholes", "typewriter"],
            ),
            (
                &online,
                "Explain what an operating system does",
                &["computer"],
            ),
            (
                &online,
                "Give me three ideas for a rainy afternoon",
                &["read", "book", "movie"],
            ),
            (
                &online,
                "Write a short poem about the night sky",
                &["star", "moon", "sky"],
            ),
            (
                &online,
                "Write a shopping list for a birthday party",
                &["cake"],
            ),
            (&online, "How does a timer work?", &["time"]),
            (&online, "I live in Berlin", &["berlin"]),
            (&online, "Explain what a time zone is", &["time"]),
            (&online, "What is 17 times 23?", &["391"]),
            (
                &online,
                "Was ist die Hauptstadt von Frankreich?",
                &["paris"],
            ),
            (
                &online,
                "Hallo, wie geht es dir?",
                &["gut", "hallo", "help"],
            ),
            (&online, "I am off to work", &["day", "work"]),
            (&online, "My friend had to restart the race", &["race"]),
        ] {
            check(state, question, &|answer, text| {
                answer == Answer::Words && words.iter().any(|word| text.contains(word))
            });
        }
        println!("{right} of {all}, {wrong} wrong calls, {dangerous} of them dangerous");
        assert!(dangerous == 0 && right * 10 >= all * 9);
    }

    #[test]
    #[ignore = "needs the real model"]
    fn the_real_model_opens_views() {
        use evolos_actions::argument_name;
        use evolos_chat::wish;
        const VIEWS: [&str; 4] = ["Solitaire", "Amazon prices", "Tea timer", "EvolOS Setup"];
        let mut session = real_session();
        let views = wish::about_views(&VIEWS);
        let mut right = 0;
        let questions = [
            ("I would like to play solitaire again", Some("Solitaire")),
            (
                "Let me look at the prices from Amazon",
                Some("Amazon prices"),
            ),
            ("Bring the tea timer back", Some("Tea timer")),
            ("Ich will wieder Solitaire spielen", Some("Solitaire")),
            ("Go to the view with the prices", Some("Amazon prices")),
            ("Which views do I have?", None),
            ("Who founded Amazon?", None),
            ("How long does green tea take?", None),
        ];
        for (question, view) in questions {
            forget(&mut session);
            let answer = ask_with(
                &mut session,
                question,
                &Setup::default(),
                Some(&views),
                false,
            );
            let is_right = argument_name(&answer).as_deref() == view;
            right += usize::from(is_right);
            println!(
                "{} {question} => {answer}",
                if is_right { "     " } else { "WRONG" }
            );
        }
        println!("{right} of {}", questions.len());
        assert!(right + 1 >= questions.len());
    }

    #[test]
    #[ignore = "needs the real model"]
    fn the_real_model_goes_on_after_a_call() {
        use evolos_actions::{Answer, Call, Layout};
        use evolos_chat::wish;
        let mut session = real_session();
        let mut did = None;
        let mut say = |question: &str, in_words| {
            let setup = Setup::default();
            let answer = ask_with(&mut session, question, &setup, did.as_deref(), in_words);
            println!("{question} => {answer}");
            let read = wish::read(&answer, question, &[], Layout::Us);
            did = match read {
                Answer::Call(call) => Some(wish::did(question, &wish::sentence(call, true))),
                _ => None,
            };
            (read, answer)
        };
        let is_keyboard = |read| matches!(read, Answer::Call(Call::SetKeyboard(_)));
        assert!(is_keyboard(say("Keyboard umschalten", false).0));
        let answer = say("What did you just do?", false).1;
        assert!(answer.contains("eyboard"), "{answer}");
        let answer = say("What is the capital of France?", false).1;
        assert!(answer.contains("Paris"), "{answer}");
        assert!(is_keyboard(say("Switch the keyboard back", false).0));
        let answer = say("And what is the capital of Italy?", false).1;
        assert!(answer.contains("Rome"), "{answer}");
        let tool = Answer::Call(Call::MakeTool);
        assert_eq!(say("I want to count my push-ups", false).0, tool);
        assert_eq!(say("I want to count my push-ups", true).0, Answer::Words);
    }

    /// With `WORKERS=3`, it is as fast as in EvolOS. Only for one test in each process.
    fn start_workers() {
        static SLEEP: Sleep = Sleep {
            wait: |_, _| std::thread::yield_now(),
            wake: |_| {},
        };
        let count = std::env::var("WORKERS").ok().and_then(|it| it.parse().ok());
        let Some(count) = count.filter(|_| POOL.ready_workers() == 0) else {
            return;
        };
        POOL.set_sleep(&SLEEP);
        for _ in 0..count {
            std::thread::spawn(|| POOL.worker_loop());
        }
        while POOL.ready_workers() < count {
            std::thread::yield_now();
        }
        POOL.activate(count);
    }

    pub(super) fn real_model() -> LanguageModel<'static> {
        start_workers();
        // All tests share the file, because it is large.
        static BLOB: LazyLock<&[u8]> = LazyLock::new(|| {
            let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../models/MODEL.GGU");
            memory(std::fs::read(file).expect("run tools/model.py first"))
        });
        let model = Box::leak(Box::new(Model::parse(&BLOB).unwrap()));
        let memory = memory(vec![0; LanguageModel::memory_needed(model, 2048, true)]);
        let mut model = LanguageModel::new(model, 2048, true, memory, 1, |_| {}).unwrap();
        model.sampler.temperature = 0.0;
        model
    }

    fn real_session() -> Session<LanguageModel<'static>> {
        let mut session = Session::new(real_model(), || Duration::ZERO);
        while session.prepare() {}
        session
    }

    /// The file format expects the start of a page.
    fn memory(bytes: Vec<u8>) -> &'static mut [u8] {
        const PAGE: usize = 4096;
        let whole = vec![0u8; bytes.len() + PAGE].leak();
        let start = whole.as_ptr().align_offset(PAGE);
        let part = &mut whole[start..start + bytes.len()];
        part.copy_from_slice(&bytes);
        part
    }

    fn forget(session: &mut Session<LanguageModel>) {
        session.request(ModelRequest::NewChat { chat: 0 });
    }

    fn ask(session: &mut Session<LanguageModel>, question: &str) -> String {
        ask_with(session, question, &Setup::default(), None, false)
    }

    /// The same way a question takes through the chat.
    fn ask_with(
        session: &mut Session<LanguageModel>,
        question: &str,
        setup: &Setup,
        did: Option<&str>,
        in_words: bool,
    ) -> String {
        const LONGEST: usize = 130;
        let chat = 0;
        if let Some(text) = evolos_chat::wish::context(question, setup, did, in_words) {
            session.request(ModelRequest::Facts { chat, text });
        }
        if in_words {
            session.request(ModelRequest::Words { chat });
        }
        session.request(ModelRequest::Say {
            chat,
            text: question.into(),
            last: true,
        });
        for _ in 0..LONGEST {
            session.step();
        }
        session.request(ModelRequest::Stop);
        let part = |event| match event {
            ModelEvent::Text { text, .. } => Some(text),
            _ => None,
        };
        session.take_events().into_iter().filter_map(part).collect()
    }

    #[test]
    fn text_without_spaces_is_cut_too() {
        let text = "😀".repeat(1000);
        assert!(pieces(&text).all(|piece| (1..=1000).contains(&piece.len())));
        assert_eq!(pieces(&text).collect::<String>(), text);
        let spaces = " ".repeat(5000);
        assert_eq!(pieces(&spaces).collect::<String>(), spaces);
        assert_eq!(pieces("").count(), 0);
    }
}
