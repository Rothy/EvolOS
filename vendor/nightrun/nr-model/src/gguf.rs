//! Reads GGUF v2 and v3. The weights stay where they are in the file, only the
//! tokenizer is built in memory.

use alloc::{borrow::Cow, format, string::String, vec::Vec};

use nr_token::{
    blob::Template,
    build::{build, BuildError, Source},
};

use crate::format::{
    Arch, Meta, Model, ParseError, TensorDtype, TensorEntry, TensorKind, FLAG_TIED_EMBEDDINGS,
    NAME_LEN,
};
use crate::infer::Weights;

pub const MAGIC: [u8; 4] = *b"GGUF";

/// Real files have some dozens.
const MAX_PAIRS: usize = 1 << 12;
/// Real files have some hundreds.
const MAX_TENSORS: usize = 1 << 14;
const MAX_DIMS: usize = 4;
const DEFAULT_ALIGNMENT: u64 = 32;

const TYPE_CONTROL: i32 = 3;
const TYPE_USER_DEFINED: i32 = 4;

const CUT: ParseError = ParseError::TooShort;

#[derive(Clone, Copy)]
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: u64) -> Result<&'a [u8], ParseError> {
        let count = usize::try_from(count).map_err(|_| CUT)?;
        let end = self.pos.checked_add(count).ok_or(CUT)?;
        let part = self.bytes.get(self.pos..end).ok_or(CUT)?;
        self.pos = end;
        Ok(part)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ParseError> {
        let mut bytes = [0; N];
        bytes.copy_from_slice(self.take(N as u64)?);
        Ok(bytes)
    }

    fn u32(&mut self) -> Result<u32, ParseError> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64, ParseError> {
        self.array().map(u64::from_le_bytes)
    }

    fn string(&mut self) -> Result<&'a [u8], ParseError> {
        let length = self.u64()?;
        self.take(length)
    }

    fn text(&mut self) -> Result<&'a str, ParseError> {
        core::str::from_utf8(self.string()?).map_err(|_| ParseError::NotUtf8)
    }

    /// A count of things that take at least `size` bytes each.
    fn count(&mut self, size: usize, most: usize) -> Result<usize, ParseError> {
        let count = usize::try_from(self.u64()?).map_err(|_| CUT)?;
        if count > (self.bytes.len() - self.pos) / size {
            return Err(CUT);
        }
        if count > most {
            return Err(ParseError::BadTable);
        }
        Ok(count)
    }

    fn value(&mut self) -> Result<Value<'a>, ParseError> {
        let kind = self.u32()?;
        Ok(match kind {
            0 => Value::Integer(self.array::<1>()?[0].into()),
            2 => Value::Integer(u16::from_le_bytes(self.array()?).into()),
            4 => Value::Integer(self.u32()?.into()),
            5 => match u64::try_from(i32::from_le_bytes(self.array()?)) {
                Ok(number) => Value::Integer(number),
                Err(_) => Value::Other,
            },
            6 => Value::Float(f32::from_bits(self.u32()?)),
            8 => Value::Text(self.string()?),
            9 => self.list()?,
            10 => Value::Integer(self.u64()?),
            12 => Value::Float(f64::from_bits(self.u64()?) as f32),
            _ => {
                self.take(size_of_value(kind).ok_or(ParseError::BadTable)?)?;
                Value::Other
            }
        })
    }

    fn list(&mut self) -> Result<Value<'a>, ParseError> {
        const TEXT: u32 = 8;
        const I32: u32 = 5;
        let kind = self.u32()?;
        if kind == TEXT {
            let count = self.count(8, usize::MAX)?;
            let strings = Strings {
                reader: *self,
                left: count,
            };
            for _ in 0..count {
                self.string()?;
            }
            return Ok(Value::Texts(strings));
        }
        let size = size_of_value(kind).ok_or(ParseError::BadTable)?;
        let count = self.count(size as usize, usize::MAX)?;
        let bytes = self.take(count as u64 * size)?;
        Ok(if kind == I32 {
            Value::Integers(bytes)
        } else {
            Value::Other
        })
    }
}

/// Of the types whose values all have the same size.
fn size_of_value(kind: u32) -> Option<u64> {
    match kind {
        0 | 1 | 7 => Some(1),
        2 | 3 => Some(2),
        4..=6 => Some(4),
        10..=12 => Some(8),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Value<'a> {
    Integer(u64),
    Float(f32),
    Text(&'a [u8]),
    Texts(Strings<'a>),
    /// Each has four bytes.
    Integers(&'a [u8]),
    /// Correct, but nothing here needs it.
    Other,
}

/// Strings that were already read once, so all of them are there.
#[derive(Clone, Copy)]
struct Strings<'a> {
    reader: Reader<'a>,
    left: usize,
}

impl<'a> Iterator for Strings<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        self.left = self.left.checked_sub(1)?;
        self.reader.string().ok()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}

impl ExactSizeIterator for Strings<'_> {}

struct Pairs<'a>(Vec<(&'a str, Value<'a>)>);

impl<'a> Pairs<'a> {
    fn get(&self, key: &str) -> Option<Value<'a>> {
        let mut pairs = self.0.iter().rev();
        pairs
            .find(|(name, _)| *name == key)
            .map(|&(_, value)| value)
    }

    fn text(&self, key: &str) -> Result<Option<&'a str>, ParseError> {
        match self.get(key) {
            Some(Value::Text(bytes)) => match core::str::from_utf8(bytes) {
                Ok(text) => Ok(Some(text)),
                Err(_) => Err(ParseError::NotUtf8),
            },
            _ => Ok(None),
        }
    }

    fn integer(&self, key: &str) -> Option<u32> {
        match self.get(key) {
            Some(Value::Integer(number)) => u32::try_from(number).ok(),
            _ => None,
        }
    }

    fn float(&self, key: &str) -> Option<f32> {
        match self.get(key) {
            Some(Value::Float(number)) => Some(number),
            _ => None,
        }
    }
}

pub fn parse(blob: &[u8]) -> Result<Model<'_>, ParseError> {
    let mut reader = Reader {
        bytes: blob,
        pos: 0,
    };
    if reader.array()? != MAGIC {
        return Err(ParseError::BadMagic);
    }
    let version = reader.u32()?;
    if !(2..=3).contains(&version) {
        return Err(ParseError::BadVersion(version));
    }
    // The counts come before the tables, and both limits protect the memory.
    let tensors = reader.u64()?;
    let count = reader.count(13, MAX_PAIRS)?;
    let mut pairs = Pairs(Vec::with_capacity(count));
    for _ in 0..count {
        pairs.0.push((reader.text()?, reader.value()?));
    }

    let (arch, template) = architecture(&pairs)?;
    let mut meta = meta(&pairs, arch)?;
    let (entries, data) = tensor_table(reader, tensors, &pairs)?;
    if !entries.iter().any(|e| e.kind == TensorKind::Output as u16) {
        meta.flags |= FLAG_TIED_EMBEDDINGS;
    }
    let tokenizer = Cow::Owned(tokenizer(&pairs, template)?);
    let model = Model::new(meta, entries, tokenizer, data, None, blob)?;
    Weights::new(&model)?;
    Ok(model)
}

/// Only conventional dense transformers.
fn architecture(pairs: &Pairs) -> Result<(Arch, Template), ParseError> {
    let name = pairs
        .text("general.architecture")?
        .ok_or(ParseError::MissingKey("general.architecture"))?;
    let known = match name {
        "llama" => (Arch::Llama3, Template::Llama3),
        "qwen3" => (Arch::Qwen3, Template::ChatMl),
        "granite" => (Arch::Granite, Template::Granite),
        _ => return Err(ParseError::Unsupported("architecture")),
    };
    for key in [
        "ssm_conv_kernel",
        "ssm_state_size",
        "expert_count",
        "expert_used_count",
    ] {
        if pairs.integer(&format!("{name}.{key}")).unwrap_or(0) != 0 {
            return Err(ParseError::Unsupported(key));
        }
    }
    Ok(known)
}

fn meta(pairs: &Pairs, arch: Arch) -> Result<Meta, ParseError> {
    let family = match arch {
        Arch::Llama3 => "llama",
        Arch::Qwen3 => "qwen3",
        Arch::Granite => "granite",
    };
    let key = |name: &str| format!("{family}.{name}");
    let integer = |name: &'static str| {
        pairs
            .integer(&key(name))
            .ok_or(ParseError::MissingKey(name))
    };
    let float = |name: &'static str| pairs.float(&key(name)).ok_or(ParseError::MissingKey(name));

    let dim = integer("embedding_length")?;
    let n_heads = integer("attention.head_count")?;
    let head_dim = match pairs.integer(&key("attention.key_length")) {
        Some(length) => length,
        None => dim.checked_div(n_heads).ok_or(ParseError::BadTable)?,
    };
    let Some(Value::Texts(tokens)) = pairs.get(TOKENS) else {
        return Err(ParseError::MissingKey(TOKENS));
    };
    let (embed_scale, attn_scale, residual_scale, logit_scale) = match arch {
        Arch::Granite => (
            float("embedding_scale")?,
            float("attention.scale")?,
            float("residual_scale")?,
            float("logit_scale")?,
        ),
        _ => (1.0, 0.0, 1.0, 1.0),
    };
    Ok(Meta {
        arch,
        dim,
        n_layers: integer("block_count")?,
        n_heads,
        n_kv_heads: integer("attention.head_count_kv")?,
        head_dim,
        ffn_dim: integer("feed_forward_length")?,
        vocab: tokens.left as u32,
        ctx_train: integer("context_length")?,
        rope_theta: float("rope.freq_base")?,
        norm_eps: float("attention.layer_norm_rms_epsilon")?,
        rope_factor: pairs.float("llama.rope.scaling.factor").unwrap_or(0.0),
        rope_low: 0.0,
        rope_high: 0.0,
        rope_orig_ctx: 0.0,
        flags: 0,
        embed_scale,
        attn_scale,
        residual_scale,
        logit_scale,
        name: name(pairs)?,
    })
}

fn name(pairs: &Pairs) -> Result<[u8; NAME_LEN], ParseError> {
    let quantization = match pairs.integer("general.file_type") {
        Some(7) => "Q8_0",
        Some(14) => "Q4_K_S",
        Some(15) => "Q4_K_M",
        Some(17) => "Q5_K_M",
        Some(18) => "Q6_K",
        _ => "quantized",
    };
    let mut name = String::from(pairs.text("general.name")?.unwrap_or("Unknown Model"));
    name.truncate(name.floor_char_boundary(NAME_LEN));
    name.push(' ');
    name.push_str(quantization);
    name.truncate(name.floor_char_boundary(NAME_LEN));
    let mut bytes = [0; NAME_LEN];
    bytes[..name.len()].copy_from_slice(name.as_bytes());
    Ok(bytes)
}

const TOKENS: &str = "tokenizer.ggml.tokens";
const TYPES: &str = "tokenizer.ggml.token_type";
const MERGES: &str = "tokenizer.ggml.merges";
const EOS: &str = "tokenizer.ggml.eos_token_id";

fn tokenizer(pairs: &Pairs, template: Template) -> Result<Vec<u8>, ParseError> {
    if pairs.text("tokenizer.ggml.model")? != Some("gpt2") {
        return Err(ParseError::Unsupported("tokenizer"));
    }
    let splitter = match template {
        Template::Llama3 => "llama-bpe",
        Template::ChatMl => "qwen2",
        Template::Granite => "dbrx",
    };
    if pairs
        .text("tokenizer.ggml.pre")?
        .is_some_and(|name| name != splitter)
    {
        return Err(ParseError::Unsupported("splitter of the tokenizer"));
    }
    let Some(Value::Texts(tokens)) = pairs.get(TOKENS) else {
        return Err(ParseError::MissingKey(TOKENS));
    };
    let Some(Value::Integers(types)) = pairs.get(TYPES) else {
        return Err(ParseError::MissingKey(TYPES));
    };
    let merges = match pairs.get(MERGES) {
        Some(Value::Texts(merges)) => merges,
        _ => return Err(ParseError::MissingKey(MERGES)),
    };
    let (types, _) = types.as_chunks::<4>();
    if types.len() != tokens.len() {
        return Err(ParseError::BadTable);
    }
    let is_control =
        |kind: &[u8; 4]| matches!(i32::from_le_bytes(*kind), TYPE_CONTROL | TYPE_USER_DEFINED);
    build(Source {
        template,
        tokens: tokens.zip(types.iter().map(is_control)),
        merges,
        bos: pairs.integer("tokenizer.ggml.bos_token_id"),
        eos: pairs.integer(EOS).ok_or(ParseError::MissingKey(EOS))?,
    })
    .map_err(|error| match error {
        BuildError::NotUtf8 => ParseError::NotUtf8,
        error => ParseError::Tokenizer(error),
    })
}

/// Which part of the model a tensor is, or `None` if nothing here needs it.
fn place(name: &str) -> Option<(TensorKind, u16)> {
    use TensorKind::*;
    let name = name.strip_suffix(".weight")?;
    let Some(rest) = name.strip_prefix("blk.") else {
        let kind = match name {
            "token_embd" => TokEmbed,
            "output_norm" => OutputNorm,
            "output" => Output,
            "rope_freqs" => RopeFreqs,
            _ => return None,
        };
        return Some((kind, 0));
    };
    let (layer, part) = rest.split_once('.')?;
    let kind = match part {
        "attn_norm" => AttnNorm,
        "attn_q" => AttnQ,
        "attn_k" => AttnK,
        "attn_v" => AttnV,
        "attn_output" => AttnO,
        "attn_q_norm" => AttnQNorm,
        "attn_k_norm" => AttnKNorm,
        "ffn_norm" => FfnNorm,
        "ffn_gate" => FfnGate,
        "ffn_up" => FfnUp,
        "ffn_down" => FfnDown,
        _ => return None,
    };
    Some((kind, layer.parse().ok()?))
}

fn tensor_table<'a>(
    mut reader: Reader<'a>,
    count: u64,
    pairs: &Pairs,
) -> Result<(Vec<TensorEntry>, &'a [u8]), ParseError> {
    let count = usize::try_from(count).map_err(|_| CUT)?;
    if count > (reader.bytes.len() - reader.pos) / 24 {
        return Err(CUT);
    }
    if count > MAX_TENSORS {
        return Err(ParseError::BadTable);
    }
    let alignment = match pairs.integer("general.alignment") {
        Some(alignment) => alignment.into(),
        None => DEFAULT_ALIGNMENT,
    };
    // The format asks for multiples of 8, the numbers in it need 4.
    if alignment < 8 || !alignment.is_power_of_two() {
        return Err(ParseError::BadTable);
    }

    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let name = reader.text()?;
        if name.contains(".ssm_") || name.contains("ffn_gate_exps") || name.ends_with(".bias") {
            return Err(ParseError::Unsupported("tensor"));
        }
        let dims = reader.u32()? as usize;
        if !(1..=MAX_DIMS).contains(&dims) {
            return Err(ParseError::BadTable);
        }
        let mut shape = [1; MAX_DIMS];
        for size in &mut shape[..dims] {
            *size = reader.u64()?;
        }
        let kind = reader.u32()?;
        let offset = reader.u64()?;
        let Some((part, layer)) = place(name) else {
            continue;
        };
        let dtype = match kind {
            0 => TensorDtype::F32,
            8 => TensorDtype::Q8_0,
            12 => TensorDtype::Q4K,
            14 => TensorDtype::Q6K,
            _ => return Err(ParseError::Unsupported("kind of numbers")),
        };
        let [cols, rows, 1, 1] = shape else {
            return Err(ParseError::BadTable);
        };
        let number = |size: u64| u32::try_from(size).map_err(|_| ParseError::BadTable);
        let (rows, cols) = (number(rows)?, number(cols)?);
        if offset % alignment != 0 {
            return Err(ParseError::BadTable);
        }
        entries.push(TensorEntry {
            kind: part as u16,
            layer,
            dtype,
            offset,
            size: dtype.matrix_size(rows, cols).ok_or(ParseError::BadTable)?,
            rows,
            cols,
        });
    }
    let start = (reader.pos as u64).next_multiple_of(alignment);
    let data = reader.bytes.get(start as usize..).ok_or(CUT)?;
    for entry in &entries {
        let end = entry.offset.checked_add(entry.size).ok_or(CUT)?;
        if end > data.len() as u64 {
            return Err(CUT);
        }
    }
    Ok((entries, data))
}
