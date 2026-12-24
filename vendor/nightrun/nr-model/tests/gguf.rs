//! Small generated GGUF files, correct and broken ones. A broken file must end
//! in an error, never in a panic, a hang or a read outside of the file.

use nr_model::format::{Model, ParseError};
use nr_model::{InferCtx, TensorDtype, TensorKind};
use nr_token::build::BuildError;
use nr_token::Tokenizer;

const U32: u32 = 4;
const F32: u32 = 6;
const TEXT: u32 = 8;
const LIST: u32 = 9;
const DIM: u64 = 32;
const TOKENS: u64 = 256 + 4;

#[derive(Clone)]
struct Tensor {
    name: String,
    dims: Vec<u64>,
    kind: u32,
    offset: u64,
}

#[derive(Clone)]
struct File {
    version: u32,
    pairs: Vec<(Vec<u8>, u32, Vec<u8>)>,
    tensors: Vec<Tensor>,
    data: Vec<u8>,
    alignment: usize,
}

fn text(value: &[u8]) -> Vec<u8> {
    [&(value.len() as u64).to_le_bytes(), value].concat()
}

fn list(kind: u32, count: u64, items: &[u8]) -> Vec<u8> {
    [&kind.to_le_bytes()[..], &count.to_le_bytes(), items].concat()
}

fn texts(values: &[Vec<u8>]) -> Vec<u8> {
    let items: Vec<u8> = values.iter().flat_map(|value| text(value)).collect();
    list(TEXT, values.len() as u64, &items)
}

/// The visible letters of GPT-2 vocabularies, in the order of the bytes.
fn letters() -> Vec<char> {
    let mut hidden = 0x100..;
    (0..0x100u32)
        .map(|byte| match byte {
            0x21..=0x7e | 0xa1..=0xac | 0xae..=0xff => byte,
            _ => hidden.next().unwrap(),
        })
        .map(|letter| char::from_u32(letter).unwrap())
        .collect()
}

fn vocabulary() -> Vec<Vec<u8>> {
    let mut names: Vec<Vec<u8>> = letters()
        .into_iter()
        .map(|letter| letter.to_string().into_bytes())
        .collect();
    for name in ["ab", "<|im_start|>", "<|im_end|>", "<|endoftext|>"] {
        names.push(name.into());
    }
    names
}

impl File {
    fn new() -> File {
        let mut file = File {
            version: 3,
            pairs: Vec::new(),
            tensors: Vec::new(),
            data: Vec::new(),
            alignment: 32,
        };
        file.text("general.architecture", "qwen3");
        file.text("general.name", "Test");
        file.number("general.file_type", 7);
        for (key, value) in [
            ("embedding_length", DIM as u32),
            ("block_count", 1),
            ("attention.head_count", 2),
            ("attention.head_count_kv", 1),
            ("attention.key_length", 32),
            ("feed_forward_length", 64),
            ("context_length", 64),
        ] {
            file.number(&format!("qwen3.{key}"), value);
        }
        file.float("qwen3.rope.freq_base", 10000.0);
        file.float("qwen3.attention.layer_norm_rms_epsilon", 1e-6);
        file.text("tokenizer.ggml.model", "gpt2");
        file.text("tokenizer.ggml.pre", "qwen2");
        file.set("tokenizer.ggml.tokens", LIST, texts(&vocabulary()));
        let types: Vec<u8> = (0..TOKENS as i32)
            .flat_map(|id| if id > 256 { 3i32 } else { 1 }.to_le_bytes())
            .collect();
        file.set("tokenizer.ggml.token_type", LIST, list(5, TOKENS, &types));
        file.set("tokenizer.ggml.merges", LIST, texts(&[b"a b".to_vec()]));
        file.number("tokenizer.ggml.eos_token_id", 258);

        file.tensor("token_embd.weight", &[DIM, TOKENS], 8);
        for (name, dims) in [
            ("attn_norm", &[DIM][..]),
            ("attn_q_norm", &[32]),
            ("attn_k_norm", &[32]),
            ("attn_q", &[DIM, 64]),
            ("attn_k", &[DIM, 32]),
            ("attn_v", &[DIM, 32]),
            ("attn_output", &[64, DIM]),
            ("ffn_norm", &[DIM]),
            ("ffn_gate", &[DIM, 64]),
            ("ffn_up", &[DIM, 64]),
            ("ffn_down", &[64, DIM]),
        ] {
            let kind = if dims.len() == 1 { 0 } else { 8 };
            file.tensor(&format!("blk.0.{name}.weight"), dims, kind);
        }
        file.tensor("output_norm.weight", &[DIM], 0);
        file
    }

    fn set(&mut self, key: &str, kind: u32, value: Vec<u8>) {
        self.remove(key);
        self.pairs.push((key.into(), kind, value));
    }

    fn remove(&mut self, key: &str) {
        self.pairs.retain(|(name, ..)| name != key.as_bytes());
    }

    fn text(&mut self, key: &str, value: &str) {
        self.set(key, TEXT, text(value.as_bytes()));
    }

    fn number(&mut self, key: &str, value: u32) {
        self.set(key, U32, value.to_le_bytes().into());
    }

    fn float(&mut self, key: &str, value: f32) {
        self.set(key, F32, value.to_le_bytes().into());
    }

    fn tensor(&mut self, name: &str, dims: &[u64], kind: u32) {
        let count: u64 = dims.iter().product();
        let bytes = if kind == 0 {
            count * 4
        } else {
            count / 32 * 34
        };
        self.tensors.push(Tensor {
            name: name.into(),
            dims: dims.into(),
            kind,
            offset: self.data.len() as u64,
        });
        let start = self.data.len();
        self.data
            .extend((0..bytes).map(|place| (place * 7 % 61) as u8));
        if kind == 0 {
            self.data[start..].copy_from_slice(&1f32.to_le_bytes().repeat(count as usize));
        }
        let end = self.data.len().next_multiple_of(self.alignment);
        self.data.resize(end, 0);
    }

    fn find(&mut self, name: &str) -> &mut Tensor {
        let mut tensors = self.tensors.iter_mut();
        tensors.find(|tensor| tensor.name == name).unwrap()
    }

    fn head(&self) -> Vec<u8> {
        let mut bytes = b"GGUF".to_vec();
        bytes.extend(self.version.to_le_bytes());
        bytes.extend((self.tensors.len() as u64).to_le_bytes());
        bytes.extend((self.pairs.len() as u64).to_le_bytes());
        for (key, kind, value) in &self.pairs {
            bytes.extend(text(key));
            bytes.extend(kind.to_le_bytes());
            bytes.extend(value);
        }
        for tensor in &self.tensors {
            bytes.extend(text(tensor.name.as_bytes()));
            bytes.extend((tensor.dims.len() as u32).to_le_bytes());
            bytes.extend(tensor.dims.iter().flat_map(|size| size.to_le_bytes()));
            bytes.extend(tensor.kind.to_le_bytes());
            bytes.extend(tensor.offset.to_le_bytes());
        }
        bytes
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = self.head();
        bytes.resize(bytes.len().next_multiple_of(self.alignment), 0);
        bytes.extend(&self.data);
        bytes
    }

    fn error(&self) -> ParseError {
        error(&self.bytes())
    }
}

/// Like the cell gets it, at the start of a page.
struct Page {
    words: Vec<u64>,
    length: usize,
}

impl Page {
    fn new(bytes: &[u8]) -> Page {
        let mut words = vec![0u64; bytes.len().div_ceil(8)];
        for (word, part) in words.iter_mut().zip(bytes.chunks(8)) {
            let mut whole = [0; 8];
            whole[..part.len()].copy_from_slice(part);
            *word = u64::from_ne_bytes(whole);
        }
        Page {
            words,
            length: bytes.len(),
        }
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: The words hold at least this many bytes.
        unsafe { core::slice::from_raw_parts(self.words.as_ptr().cast(), self.length) }
    }
}

fn error(bytes: &[u8]) -> ParseError {
    match Model::parse(Page::new(bytes).bytes()) {
        Err(error) => error,
        Ok(_) => panic!("the file is broken"),
    }
}

/// Runs the model for some tokens. Returns whether the file was accepted.
fn run(bytes: &[u8]) -> bool {
    let page = Page::new(bytes);
    let Ok(model) = Model::parse(page.bytes()) else {
        return false;
    };
    let Ok(tokenizer) = Tokenizer::parse(&model.tokenizer_blob) else {
        return false;
    };
    let mut memory = Vec::new();
    let mut take = |bytes: usize, align: usize| {
        let mut part = vec![0u8; bytes + align];
        let start = part.as_ptr().align_offset(align);
        let place = part[start..].as_mut_ptr();
        memory.push(part);
        place
    };
    let mut context = InferCtx::new(&model, 16, &mut take).unwrap();
    let mut tokens = Vec::new();
    tokenizer.encode_text("cab", &mut tokens);
    assert!(context.prefill(&tokens).len() == model.meta.vocab as usize);
    context.forward(0);
    true
}

#[test]
fn a_correct_file_is_read() {
    let page = Page::new(&File::new().bytes());
    let model = Model::parse(page.bytes()).unwrap();
    assert_eq!(model.meta.name_str(), "Test Q8_0");
    assert_eq!((model.meta.dim, model.meta.vocab), (DIM as u32, 260));
    let embed = model.tensor(TensorKind::TokEmbed, 0).unwrap();
    assert_eq!((embed.dtype, embed.rows), (TensorDtype::Q8_0, 260));
    assert_eq!(embed.bytes[..3], [0, 7, 14]);
    assert!(model.verify_data(|_, _| panic!("nothing to compare")));

    let tokenizer = Tokenizer::parse(&model.tokenizer_blob).unwrap();
    let mut tokens = Vec::new();
    tokenizer.encode_text("cab <|im_end|>\0", &mut tokens);
    let bytes: Vec<u8> = tokens
        .iter()
        .flat_map(|&token| tokenizer.token_bytes(token).to_vec())
        .collect();
    assert_eq!(bytes, b"cab <|im_end|>\0");
    assert_eq!(tokens[..2], [u32::from(b'c'), 256]);
    assert!(tokens.iter().all(|&token| !tokenizer.is_control(token)));
    let specials = tokenizer.specials;
    assert_eq!((specials.bos, specials.eos, specials.eot), (258, 258, 258));
    assert_eq!((specials.start_header, specials.end_of_text), (257, 259));
}

#[test]
fn it_runs() {
    assert!(run(&File::new().bytes()));
    let mut old = File::new();
    old.version = 2;
    assert!(run(&old.bytes()));
}

#[test]
fn a_mapped_file_ends_with_zeros() {
    let mut bytes = File::new().bytes();
    bytes.extend([0; 4096]);
    assert!(run(&bytes));
}

#[test]
fn the_alignment_can_differ() {
    for alignment in [8, 64, 4096] {
        let mut file = File::new();
        let tensors = std::mem::take(&mut file.tensors);
        file.data.clear();
        file.alignment = alignment;
        for tensor in tensors {
            file.tensor(&tensor.name, &tensor.dims, tensor.kind);
        }
        file.number("general.alignment", alignment as u32);
        assert!(run(&file.bytes()), "{alignment}");
    }
    for alignment in [0, 1, 4, 24, u32::MAX] {
        let mut file = File::new();
        file.number("general.alignment", alignment);
        assert_eq!(file.error(), ParseError::BadTable, "{alignment}");
    }
}

#[test]
fn every_cut_is_noticed() {
    let whole = File::new().bytes();
    let last = File::new().tensors.last().unwrap().clone();
    let data = whole.len() - File::new().data.len();
    let end = data + last.offset as usize + DIM as usize * 4;
    for length in (4..end).step_by(3).chain([end - 1]) {
        assert_eq!(error(&whole[..length]), ParseError::TooShort, "{length}");
    }
    for length in 0..4 {
        assert_eq!(error(&whole[..length]), ParseError::TooShort);
    }
}

#[test]
fn no_change_of_a_byte_breaks_out() {
    let whole = File::new().bytes();
    let head = File::new().head().len();
    let mut accepted = 0;
    for place in 0..head {
        for value in [0, 1, 0x7f, 0x80, 0xff, whole[place] ^ 1] {
            let mut bytes = whole.clone();
            bytes[place] = value;
            accepted += usize::from(run(&bytes));
        }
    }
    assert!(accepted > 0);
}

#[test]
fn huge_counts_in_a_short_file_are_refused() {
    let whole = File::new().bytes();
    for count in [1 << 13, 1 << 32, u64::MAX / 8, u64::MAX] {
        for place in [8, 16] {
            let mut bytes = whole.clone();
            bytes[place..place + 8].copy_from_slice(&u64::to_le_bytes(count));
            error(&bytes);
        }
        for (key, kind) in [("tokens", TEXT), ("merges", TEXT), ("token_type", 5)] {
            let mut file = File::new();
            let key = format!("tokenizer.ggml.{key}");
            file.set(&key, LIST, list(kind, count, &[]));
            file.error();
        }
        let mut file = File::new();
        file.set("general.name", TEXT, count.to_le_bytes().into());
        file.error();
    }
}

#[test]
fn many_pairs_and_tensors_are_refused() {
    let mut file = File::new();
    for number in 0..5000 {
        file.pairs
            .push((format!("{number}").into(), U32, vec![0; 4]));
    }
    assert_eq!(file.error(), ParseError::BadTable);
    let mut file = File::new();
    for _ in 0..20_000 {
        file.tensors.push(file.tensors[0].clone());
    }
    assert_eq!(file.error(), ParseError::BadTable);
}

#[test]
fn lists_in_lists_are_refused() {
    let mut file = File::new();
    let nested = [&LIST.to_le_bytes()[..], &1u64.to_le_bytes()].concat();
    file.set("other", LIST, nested.repeat(10_000));
    assert_eq!(file.error(), ParseError::BadTable);
}

#[test]
fn unknown_pairs_and_tensors_do_not_matter() {
    let mut file = File::new();
    for (kind, size) in [
        (0, 1),
        (1, 1),
        (2, 2),
        (3, 2),
        (5, 4),
        (7, 1),
        (10, 8),
        (11, 8),
        (12, 8),
    ] {
        file.set(&format!("other {kind}"), kind, vec![0xff; size]);
        let many = list(kind, 3, &vec![0xff; size * 3]);
        file.set(&format!("others {kind}"), LIST, many);
    }
    file.set("text", TEXT, text(b"\xff"));
    file.tensor("other.weight", &[DIM], 1);
    assert!(run(&file.bytes()));
    file.set("wrong", 13, vec![0; 8]);
    assert_eq!(file.error(), ParseError::BadTable);
}

#[test]
fn every_needed_pair_is_missed() {
    let all = File::new();
    let optional = [
        "general.name",
        "general.file_type",
        "tokenizer.ggml.pre",
        "qwen3.attention.key_length",
    ];
    for (key, ..) in &all.pairs {
        let key = str::from_utf8(key).unwrap();
        let mut file = all.clone();
        file.remove(key);
        if key == "qwen3.attention.key_length" {
            file.number("qwen3.attention.head_count", 1);
            file.find("blk.0.attn_q.weight").dims[1] = 32;
            file.find("blk.0.attn_output.weight").dims[0] = 32;
        }
        match optional.contains(&key) {
            true => assert!(run(&file.bytes()), "{key}"),
            false => {
                file.error();
                let mut file = all.clone();
                file.set(key, 7, vec![1]);
                file.error();
            }
        }
    }
}

#[test]
fn every_tensor_is_missed() {
    let all = File::new();
    for place in 0..all.tensors.len() {
        let mut file = all.clone();
        let name = file.tensors.remove(place).name;
        assert!(
            matches!(file.error(), ParseError::MissingTensor(_)),
            "{name}"
        );
        let mut file = all.clone();
        file.tensors.push(file.tensors[place].clone());
        assert_eq!(file.error(), ParseError::BadTable, "{name} twice");
    }
}

#[test]
fn wrong_shapes_are_refused() {
    let all = File::new();
    for place in 0..all.tensors.len() {
        for dims in [
            vec![],
            vec![0],
            vec![0, 0],
            vec![31],
            vec![64, 1],
            vec![DIM, DIM, DIM],
            vec![DIM, 1, 1, 1, 1],
            vec![u64::MAX, u64::MAX],
            vec![1 << 32, 1 << 32],
            vec![1 << 31, 1 << 31],
            vec![DIM, u64::from(u32::MAX)],
        ] {
            let mut file = all.clone();
            file.tensors[place].dims = dims;
            file.error();
        }
    }
}

#[test]
fn numbers_of_another_kind_are_refused() {
    let all = File::new();
    for place in 0..all.tensors.len() {
        for kind in [0, 8, 12, 14] {
            let mut file = all.clone();
            if file.tensors[place].kind != kind {
                file.tensors[place].kind = kind;
                file.error();
            }
        }
        for kind in [1, 2, 13, 30, u32::MAX] {
            let mut file = all.clone();
            file.tensors[place].kind = kind;
            assert_eq!(file.error(), ParseError::Unsupported("kind of numbers"));
        }
    }
}

#[test]
fn wrong_places_are_refused() {
    for (offset, reason) in [
        (1, ParseError::BadTable),
        (16, ParseError::BadTable),
        (1 << 20, ParseError::TooShort),
        (u64::MAX - 31, ParseError::TooShort),
    ] {
        let mut file = File::new();
        file.tensors[3].offset = offset;
        assert_eq!(file.error(), reason);
    }
}

#[test]
fn impossible_sizes_are_refused() {
    for key in [
        "embedding_length",
        "block_count",
        "attention.head_count",
        "attention.head_count_kv",
        "attention.key_length",
        "feed_forward_length",
    ] {
        for value in [0, 3, 31, 1 << 16, 1 << 31, u32::MAX] {
            let mut file = File::new();
            file.number(&format!("qwen3.{key}"), value);
            if (key, value) != ("block_count", 0) {
                file.error();
            }
        }
    }
    for value in [f32::NAN, f32::INFINITY, -1.0] {
        for key in ["rope.freq_base", "attention.layer_norm_rms_epsilon"] {
            let mut file = File::new();
            file.float(&format!("qwen3.{key}"), value);
            assert_eq!(file.error(), ParseError::BadTable);
        }
    }
}

#[test]
fn text_that_is_none_is_refused() {
    for key in [
        "general.architecture",
        "general.name",
        "tokenizer.ggml.model",
        "tokenizer.ggml.pre",
    ] {
        let mut file = File::new();
        file.set(key, TEXT, text(b"\xc3"));
        assert_eq!(file.error(), ParseError::NotUtf8, "{key}");
    }
    let mut file = File::new();
    file.pairs.push((b"\xff".to_vec(), U32, vec![0; 4]));
    assert_eq!(file.error(), ParseError::NotUtf8);

    let mut names = vocabulary();
    names[5] = b"\xe2\x82".to_vec();
    let mut file = File::new();
    file.set("tokenizer.ggml.tokens", LIST, texts(&names));
    assert_eq!(file.error(), ParseError::NotUtf8);
    let mut file = File::new();
    file.set("tokenizer.ggml.merges", LIST, texts(&[b"a \xff".to_vec()]));
    assert_eq!(file.error(), ParseError::NotUtf8);
}

#[test]
fn a_long_name_is_cut_between_letters() {
    let mut file = File::new();
    file.text("general.name", &"ü".repeat(1000));
    let page = Page::new(&file.bytes());
    let model = Model::parse(page.bytes()).unwrap();
    assert_eq!(model.meta.name_str(), "ü".repeat(24));
}

#[test]
fn other_models_are_not_called_damaged() {
    let unsupported = |change: &dyn Fn(&mut File)| {
        let mut file = File::new();
        change(&mut file);
        assert!(matches!(file.error(), ParseError::Unsupported(_)));
    };
    unsupported(&|file| file.text("general.architecture", "granitehybrid"));
    unsupported(&|file| file.text("tokenizer.ggml.model", "llama"));
    unsupported(&|file| file.text("tokenizer.ggml.pre", "other"));
    unsupported(&|file| file.number("qwen3.expert_count", 8));
    unsupported(&|file| file.tensor("blk.0.ssm_in.weight", &[DIM], 0));
    unsupported(&|file| file.tensor("blk.0.attn_q.bias", &[DIM], 0));
}

#[test]
fn a_broken_vocabulary_is_refused() {
    let with = |key: &str, names: &[Vec<u8>]| {
        let mut file = File::new();
        file.set(&format!("tokenizer.ggml.{key}"), LIST, texts(names));
        file.error()
    };
    let broken = |name: &[u8], place: usize| {
        let mut names = vocabulary();
        names[place] = name.to_vec();
        with("tokens", &names)
    };
    use BuildError::*;
    assert_eq!(broken(b"xyz", 0), ParseError::Tokenizer(MissingByte(0)));
    assert_eq!(
        broken(b"xyz", 257),
        ParseError::Tokenizer(MissingToken("<|im_start|>"))
    );
    assert_eq!(
        broken(&[b'x'; 70_000], 256),
        ParseError::Tokenizer(TooLarge)
    );
    assert_eq!(with("tokens", &vocabulary()[1..]), ParseError::BadTable);
    assert_eq!(
        with("merges", &[b"ab".to_vec()]),
        ParseError::Tokenizer(BadMerge)
    );
    assert_eq!(
        with("merges", &[b"a ".repeat(1 << 20)]),
        ParseError::Tokenizer(BadMerge)
    );
    assert_eq!(
        with("merges", &vec![b"a b".to_vec(); 700_000]),
        ParseError::Tokenizer(TooLarge)
    );
    for id in [TOKENS as u32, u32::MAX] {
        for key in ["eos", "bos"] {
            let mut file = File::new();
            file.number(&format!("tokenizer.ggml.{key}_token_id"), id);
            assert_eq!(file.error(), ParseError::Tokenizer(BadStop));
        }
    }
}

#[test]
fn merges_of_unknown_tokens_are_left_out() {
    let mut file = File::new();
    let merges = [&b"x y"[..], b"a b", b" ", b"ab c"].map(Vec::from);
    file.set("tokenizer.ggml.merges", LIST, texts(&merges));
    let page = Page::new(&file.bytes());
    let model = Model::parse(page.bytes()).unwrap();
    let tokenizer = Tokenizer::parse(&model.tokenizer_blob).unwrap();
    let mut tokens = Vec::new();
    tokenizer.encode_text("xyabc", &mut tokens);
    assert_eq!(tokens, [120, 121, 256, 99]);
}

/// Names that all want the same place must not take forever.
#[test]
fn a_vocabulary_against_the_index_is_refused_quickly() {
    let hash = |bytes: &[u8]| {
        let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
        });
        (hash ^ (hash >> 32)) as usize % 8192
    };
    let mut names = vocabulary();
    let same = (0u64..)
        .map(|number| format!("{number}").into_bytes())
        .filter(|name| hash(name) == 0);
    names.extend(same.take(2000));
    let mut file = File::new();
    file.set("tokenizer.ggml.tokens", LIST, texts(&names));
    let types = 1i32.to_le_bytes().repeat(names.len());
    file.set(
        "tokenizer.ggml.token_type",
        LIST,
        list(5, names.len() as u64, &types),
    );
    assert_eq!(file.error(), ParseError::Tokenizer(BuildError::TooLarge));
}
