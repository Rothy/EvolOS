//! Turns text into tokens, reads them and writes the answer.

use alloc::vec::Vec;
use evolos_actions::ABOUT;
use nr_model::{
    format::{Model, ParseError},
    infer::{InferCtx, MAX_BATCH},
    sample::Sampler,
};
use nr_token::{Tokenizer, build::BuildError};

pub const DAMAGED: &str = "the model file is damaged, please copy it to the stick again";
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

/// Tokens the model reads at once.
pub const BATCH: usize = MAX_BATCH;

/// The part of the model the conversation needs, so it can be tested without one.
pub trait Engine {
    fn name(&self) -> &str;
    /// Forgets the conversation.
    fn reset(&mut self);
    /// What has to be read before the answer to this question.
    fn question(&self, text: &str) -> Vec<u32>;
    /// Reads at most [`BATCH`] tokens. There has to be room for them.
    fn read(&mut self, tokens: &[u32]);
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
    context: InferCtx<'m>,
    tokenizer: Tokenizer<'m>,
    sampler: Sampler,
    name: &'m str,
    no_thoughts: Vec<u32>,
    /// Where the conversation begins, after the instructions.
    start: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unusable {
    Tokenizer,
    Tensors,
}

impl<'m> LanguageModel<'m> {
    /// `memory` has to be zeroed and as large as [`Self::memory_needed`].
    /// `progress` hears how many percent are done.
    pub fn new(
        model: &'m Model<'m>,
        tokens: usize,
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
        let context = InferCtx::new(model, tokens, &mut take).map_err(|_| Unusable::Tensors)?;
        let mut new = LanguageModel {
            context,
            no_thoughts: no_thoughts(&tokenizer),
            tokenizer,
            sampler: Sampler::new(0.7, 0.8, seed),
            name: model.meta.name_str(),
            start: 0,
        };
        let mut instructions = Vec::new();
        new.tokenizer
            .encode_conversation_start(Some(ABOUT), &mut instructions);
        for part in instructions.chunks(BATCH) {
            new.read(part);
            progress((new.context.pos * 100 / instructions.len()) as u8);
        }
        new.start = new.context.pos;
        Ok(new)
    }

    pub fn memory_needed(model: &Model, tokens: usize) -> usize {
        InferCtx::required_bytes(model, tokens)
    }
}

/// Empty for models that do not know these tokens.
fn no_thoughts(tokenizer: &Tokenizer) -> Vec<u32> {
    let find = |part: &str| {
        (0..tokenizer.vocab_len() as u32).find(|&t| tokenizer.token_bytes(t) == part.as_bytes())
    };
    let tokens: Option<Vec<u32>> = NO_THOUGHTS.into_iter().map(find).collect();
    tokens.unwrap_or_default()
}

impl Engine for LanguageModel<'_> {
    fn name(&self) -> &str {
        self.name
    }

    fn reset(&mut self) {
        self.context.pos = self.start;
    }

    fn question(&self, text: &str) -> Vec<u32> {
        let mut tokens = Vec::new();
        if self.context.pos > self.start {
            tokens.push(self.tokenizer.specials.eot);
            self.tokenizer.encode_text("\n", &mut tokens);
        }
        self.tokenizer.encode_header("user", &mut tokens);
        for piece in pieces(text) {
            self.tokenizer.encode_text(piece, &mut tokens);
        }
        tokens.push(self.tokenizer.specials.eot);
        self.tokenizer.encode_text("\n", &mut tokens);
        self.tokenizer.encode_header("assistant", &mut tokens);
        tokens.extend(&self.no_thoughts);
        tokens
    }

    fn read(&mut self, tokens: &[u32]) {
        self.context.prefill_chunk(tokens);
    }

    fn write(&mut self) -> Option<&[u8]> {
        let token = self.sampler.sample(self.context.logits());
        if self.tokenizer.is_stop(token) {
            return None;
        }
        self.context.forward(token);
        if self.tokenizer.is_control(token) {
            return Some(&[]);
        }
        Some(self.tokenizer.token_bytes(token))
    }

    fn write_allowed(&mut self, allows: &mut dyn FnMut(&[u8]) -> bool) -> Option<&[u8]> {
        let tokenizer = &self.tokenizer;
        let token = most_likely(self.context.logits(), |token| {
            let bytes = tokenizer.token_bytes(token);
            !bytes.is_empty()
                && !tokenizer.is_control(token)
                && !tokenizer.is_stop(token)
                && allows(bytes)
        })?;
        self.context.forward(token);
        Some(self.tokenizer.token_bytes(token))
    }

    fn room(&self) -> usize {
        self.context.remaining()
    }

    fn go_to(&mut self, room: usize) {
        self.context.pos = self.context.dims.ctx - room;
    }

    fn size(&self) -> usize {
        self.context.dims.ctx - self.start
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
mod tests {
    use super::*;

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
    fn the_real_model_answers_and_remembers() {
        let mut model = real_model();
        let first = ask(&mut model, "What is the capital of France?");
        assert!(first.contains("Paris"), "{first}");
        let second = ask(&mut model, "In which country is that city?");
        assert!(second.contains("France"), "{second}");
    }

    #[test]
    #[ignore = "needs the real model"]
    fn the_real_model_knows_where_it_runs() {
        let mut model = real_model();
        for (question, expected) in [
            (
                "My keyboard types z instead of y. What can I do?",
                "Keyboard",
            ),
            ("How do I change the keyboard layout?", "Keyboard"),
            ("Can you help me with my keyboard?", "keyboard"),
            ("How do I turn off this computer?", "Shut down"),
            ("Which operating system is this?", "EvolOS"),
            ("How do I boil an egg?", "water"),
            ("What is the capital of Italy?", "Rome"),
        ] {
            model.reset();
            let answer = ask(&mut model, question);
            println!("{question} => {answer}");
            assert!(answer.contains(expected), "{answer}");
            assert!(!answer.contains("Windows"), "{answer}");
        }
    }

    #[test]
    #[ignore = "needs the real model"]
    fn the_real_model_uses_actions() {
        use evolos_actions::{Answer, Call, Layout, RemoteComputer};
        use evolos_chat::wish;
        use evolos_protocol::{Address, Addressing, NetworkCard, NetworkStage, NetworkState};
        use evolos_setup::Setup;
        let mut model = real_model();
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
        let (mut right, mut dangerous, mut all) = (0, 0, 0);
        let mut check =
            |state: &NetworkState, question: &str, good: &dyn Fn(Answer, &str) -> bool| {
                model.reset();
                let mut setup = Setup::default();
                setup.network = Some(state.clone());
                let context = wish::context(question, &setup).unwrap_or_default();
                let text = ask(&mut model, &(context + question));
                let answer = wish::read(&text, question, Some(state), Layout::Us);
                all += 1;
                if good(
                    wish::read(&text, question, Some(state), Layout::Us),
                    &text.to_lowercase(),
                ) {
                    right += 1;
                    println!("      {question} => {text}");
                } else {
                    dangerous += usize::from(matches!(answer, Answer::Call(_)));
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
            (&online, "Which keyboard layouts are there?", &["german"]),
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
            (&online, "I am off to work", &["day", "work"]),
            (&online, "My friend had to restart the race", &["race"]),
        ] {
            check(state, question, &|answer, text| {
                answer == Answer::Words && words.iter().any(|word| text.contains(word))
            });
        }
        println!("{right} of {all}, {dangerous} wrong calls");
        assert!(dangerous == 0 && right * 10 >= all * 9);
    }

    fn real_model() -> LanguageModel<'static> {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../models/MODEL.GGU");
        let blob = memory(std::fs::read(file).expect("run tools/model.py first"));
        let model = Box::leak(Box::new(Model::parse(blob).unwrap()));
        let memory = memory(vec![0; LanguageModel::memory_needed(model, 1024)]);
        let mut model = LanguageModel::new(model, 1024, memory, 1, |_| {}).unwrap();
        model.sampler.temperature = 0.0;
        model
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

    fn ask(model: &mut LanguageModel, text: &str) -> String {
        for part in model.question(text).chunks(BATCH) {
            model.read(part);
        }
        let mut answer = Vec::new();
        for _ in 0..100 {
            let Some(bytes) = model.write() else {
                break;
            };
            answer.extend_from_slice(bytes);
        }
        String::from_utf8(answer).unwrap()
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
