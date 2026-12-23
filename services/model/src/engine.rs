//! Turns text into tokens, reads them and writes the answer.

use alloc::vec::Vec;
use nr_model::{
    format::Model,
    infer::{InferCtx, MAX_BATCH},
    sample::Sampler,
};
use nr_token::Tokenizer;

const SYSTEM: &str = "You are the friendly assistant built into EvolOS. You answer questions about \
    anything, explain things and write texts. Answer in plain language and keep it short. If you \
    do not know something, say so. Most questions are about everyday life, not about this \
    computer. Answer those without mentioning EvolOS.\n\n\
    About this computer: it runs EvolOS, a free, open source operating system with its own \
    kernel, made by a community. Every part of EvolOS runs in its own isolated cell. If one \
    crashes, it starts again while the others go on. The screen shows this chat and these buttons:\n\
    - Keyboard, at the top right: switches the keyboard layout between US and German.\n\
    - Shut down, at the top right: turns the computer off or restarts it.\n\
    - New chat, at the top right: starts a new conversation.\n\
    - EvolOS, at the top left: shows the cells.\n\
    EvolOS has no other programs, no app store, no browser, no files, no clipboard and no \
    shortcuts yet. You cannot press the buttons, so tell the user which one to select, for \
    example: Select **Keyboard** at the top right.";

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
    /// How many tokens still fit.
    fn room(&self) -> usize;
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
    pub fn new(
        model: &'m Model<'m>,
        tokens: usize,
        memory: &'static mut [u8],
        seed: u64,
    ) -> Result<Self, Unusable> {
        let tokenizer = Tokenizer::parse(model.tokenizer_blob).map_err(|_| Unusable::Tokenizer)?;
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
            .encode_conversation_start(Some(SYSTEM), &mut instructions);
        for part in instructions.chunks(BATCH) {
            new.read(part);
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

    fn room(&self) -> usize {
        self.context.remaining()
    }

    fn size(&self) -> usize {
        self.context.dims.ctx - self.start
    }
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
    #[ignore = "needs the real model"]
    fn the_real_model_answers_and_remembers() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../models/MODEL.NRM");
        let blob = memory(std::fs::read(file).expect("run tools/model.py first"));
        let model = Model::parse(blob).unwrap();
        let memory = memory(vec![0; LanguageModel::memory_needed(&model, 1024)]);
        let mut model = LanguageModel::new(&model, 1024, memory, 1).unwrap();
        model.sampler.temperature = 0.0;
        let first = ask(&mut model, "What is the capital of France?");
        assert!(first.contains("Paris"), "{first}");
        let second = ask(&mut model, "In which country is that city?");
        assert!(second.contains("France"), "{second}");
    }

    #[test]
    #[ignore = "needs the real model"]
    fn the_real_model_knows_where_it_runs() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../models/MODEL.NRM");
        let blob = memory(std::fs::read(file).expect("run tools/model.py first"));
        let model = Model::parse(blob).unwrap();
        let memory = memory(vec![0; LanguageModel::memory_needed(&model, 1024)]);
        let mut model = LanguageModel::new(&model, 1024, memory, 1).unwrap();
        model.sampler.temperature = 0.0;
        for (question, expected) in [
            (
                "My keyboard types z instead of y. What can I do?",
                "Keyboard",
            ),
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
    fn the_real_model_explains_the_network_and_proposes() {
        use evolos_chat::network::{Wish, facts, proposal, wish};
        use evolos_protocol::{Addressing, NetworkCard, NetworkStage, NetworkState};
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../models/MODEL.NRM");
        let blob = memory(std::fs::read(file).expect("run tools/model.py first"));
        let model = Model::parse(blob).unwrap();
        let memory = memory(vec![0; LanguageModel::memory_needed(&model, 1024)]);
        let mut model = LanguageModel::new(&model, 1024, memory, 1).unwrap();
        model.sampler.temperature = 0.0;
        let mut state = NetworkState {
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
        let mut failed = false;
        let mut check = |state: &NetworkState, question: &str, good: &dyn Fn(&str) -> bool| {
            model.reset();
            let answer = ask(&mut model, &(facts(Some(state)) + question));
            println!("{question} => {answer}");
            if !good(&answer) {
                println!("  WRONG");
                failed = true;
            }
        };
        let explains = |answer: &str, word: &str| {
            answer.to_lowercase().contains(word) && proposal(answer, "", None).is_none()
        };
        for question in ["Am I online?", "Why is the internet not working?"] {
            check(&state, question, &|answer| explains(answer, "cable"));
        }
        state.stage = NetworkStage::NoAddress;
        check(&state, "Did DHCP give me an address?", &|answer| {
            explains(answer, "no")
        });
        let wanted = wish("set address 192.168.1.50 router 192.168.1.1");
        for question in [
            "I want the address 192.168.1.50, my router is 192.168.1.1",
            "Can you give this PC the IP 192.168.1.50? The router is 192.168.1.1.",
            "Please configure the network with 192.168.1.50/24 and gateway 192.168.1.1",
            "Could this computer have the ip 192.168.1.50 with router 192.168.1.1?",
            "There is no DHCP here. Use 192.168.1.50 as address and 192.168.1.1 as router",
        ] {
            check(&state, question, &|answer| {
                proposal(answer, question, Some(&state)) == wanted
            });
        }
        for question in [
            "Go back to an automatic address, please",
            "Can you get the address from DHCP again?",
        ] {
            check(&state, question, &|answer| {
                proposal(answer, question, Some(&state)) == Some(Wish::Use(Addressing::Automatic))
            });
        }
        state.stage = NetworkStage::Online;
        let address = wish("set address 192.168.1.50/24");
        if let Some(Wish::Use(Addressing::Fixed { address, .. })) = address {
            state.address = Some(address);
        }
        state.router = Some([192, 168, 1, 1].into());
        state.names = state.router;
        check(&state, "What is my IP address?", &|answer| {
            explains(answer, "192.168.1.50")
        });
        check(&state, "Is my address automatic?", &|answer| {
            explains(answer, "yes") || explains(answer, "automatic")
        });
        check(&state, "Am I connected to the internet?", &|answer| {
            explains(answer, "yes") || explains(answer, "online")
        });
        check(&state, "What is the IP of my router?", &|answer| {
            explains(answer, "192.168.1.1")
        });
        check(&state, "What does a router do?", &|answer| {
            explains(answer, "network")
        });
        assert!(!failed);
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
