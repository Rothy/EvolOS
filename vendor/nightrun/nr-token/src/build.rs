//! Builds the tokenizer blob from the vocabulary of a GGUF file.

use alloc::vec::Vec;

use crate::blob::{Template, FLAG_CONTROL, MAGIC, VERSION};

/// Twice what the models of today need. So the heap of a cell is enough.
const MAX_TOKENS: usize = 1 << 18;
const MAX_BLOB: usize = 10 << 20;
/// More never belongs to a token, because its length has 16 bits.
const MAX_PAIR: usize = 1 << 18;
/// A real vocabulary stays far below that.
const MAX_PROBES: usize = 1024;

const HEADER: usize = 48;
const TABLE: usize = HEADER + 256 * 4;
const MERGE: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildError {
    NotUtf8,
    TooLarge,
    /// A byte that no token stands for.
    MissingByte(u8),
    MissingToken(&'static str),
    BadMerge,
    /// The end of the answer is not in the vocabulary.
    BadStop,
}

pub struct Source<T, M> {
    pub template: Template,
    /// Tokens in the order of their ids, and whether they are control tokens.
    pub tokens: T,
    /// Pairs "left right", the most important first.
    pub merges: M,
    pub bos: Option<u32>,
    pub eos: u32,
}

/// GPT-2 vocabularies write each byte as one visible letter.
const LETTERS: [Option<u8>; 0x144] = {
    let mut bytes = [None; 0x144];
    let mut hidden = 0x100;
    let mut byte = 0;
    while byte < 0x100 {
        if matches!(byte, 0x21..=0x7e | 0xa1..=0xac | 0xae..=0xff) {
            bytes[byte] = Some(byte as u8);
        } else {
            bytes[hidden] = Some(byte as u8);
            hidden += 1;
        }
        byte += 1;
    }
    bytes
};

fn decode(text: &str, out: &mut Vec<u8>) {
    for letter in text.chars() {
        match LETTERS.get(letter as usize) {
            Some(&Some(byte)) => out.push(byte),
            _ => out.extend_from_slice(letter.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
}

fn text(bytes: &[u8]) -> Result<&str, BuildError> {
    core::str::from_utf8(bytes).map_err(|_| BuildError::NotUtf8)
}

fn reserved<T>(count: usize) -> Result<Vec<T>, BuildError> {
    let mut list = Vec::new();
    list.try_reserve_exact(count)
        .map_err(|_| BuildError::TooLarge)?;
    Ok(list)
}

/// Finds tokens by their bytes. The first of several equal ones wins.
struct Index {
    slots: Vec<u32>,
}

impl Index {
    const EMPTY: u32 = u32::MAX;

    fn new(tokens: usize) -> Result<Index, BuildError> {
        let count = (tokens * 2).next_power_of_two();
        let mut slots = reserved(count)?;
        slots.resize(count, Self::EMPTY);
        Ok(Index { slots })
    }

    fn places(&self, bytes: &[u8]) -> impl Iterator<Item = usize> {
        let mask = self.slots.len() - 1;
        let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
        });
        let start = (hash ^ (hash >> 32)) as usize;
        (0..MAX_PROBES.min(self.slots.len())).map(move |step| start.wrapping_add(step) & mask)
    }

    fn insert<'a>(&mut self, id: u32, token: impl Fn(u32) -> &'a [u8]) -> Result<(), BuildError> {
        let bytes = token(id);
        for place in self.places(bytes) {
            match self.slots[place] {
                Self::EMPTY => {
                    self.slots[place] = id;
                    return Ok(());
                }
                other if token(other) == bytes => return Ok(()),
                _ => {}
            }
        }
        Err(BuildError::TooLarge)
    }

    fn find<'a>(&self, bytes: &[u8], token: impl Fn(u32) -> &'a [u8]) -> Option<u32> {
        self.places(bytes)
            .map(|place| self.slots[place])
            .take_while(|&id| id != Self::EMPTY)
            .find(|&id| token(id) == bytes)
    }
}

/// Where the bytes of a token are, as the table of the blob says it.
fn token<'a>(table: &[u8], pool: &'a [u8], id: u32) -> &'a [u8] {
    let entry = &table[id as usize * 8..][..8];
    let start = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) as usize;
    let length = u16::from_le_bytes([entry[4], entry[5]]) as usize;
    &pool[start..start + length]
}

/// Tokens around the messages: end of a turn, start and end of the header with
/// the role, end of the text.
fn special_names(template: Template) -> [&'static str; 4] {
    match template {
        Template::Llama3 => [
            "<|eot_id|>",
            "<|start_header_id|>",
            "<|end_header_id|>",
            "<|end_of_text|>",
        ],
        Template::ChatMl => ["<|im_end|>", "<|im_start|>", "<|im_end|>", "<|endoftext|>"],
        Template::Granite => [
            "<|end_of_text|>",
            "<|start_of_role|>",
            "<|end_of_role|>",
            "<|end_of_text|>",
        ],
    }
}

/// The blob that [`crate::Tokenizer::parse`] reads.
pub fn build<'a, T, M>(source: Source<T, M>) -> Result<Vec<u8>, BuildError>
where
    T: ExactSizeIterator<Item = (&'a [u8], bool)> + Clone,
    M: ExactSizeIterator<Item = &'a [u8]>,
{
    let Source {
        template,
        tokens,
        merges,
        bos,
        eos,
    } = source;
    let count = tokens.len();
    let longest = tokens.clone().map(|(name, _)| name.len()).sum::<usize>();
    if count > MAX_TOKENS || merges.len() > MAX_BLOB || longest > MAX_BLOB {
        return Err(BuildError::TooLarge);
    }
    if eos as usize >= count || bos.is_some_and(|bos| bos as usize >= count) {
        return Err(BuildError::BadStop);
    }

    let pool_start = TABLE + count * 8 + merges.len() * MERGE;
    if pool_start + longest > MAX_BLOB {
        return Err(BuildError::TooLarge);
    }
    let mut blob = reserved(pool_start + longest)?;
    blob.resize(pool_start, 0);

    // The bytes of a token are never longer than its name.
    let names = special_names(template);
    let mut specials = [None; 4];
    for (id, (name, is_control)) in tokens.enumerate() {
        let start = blob.len();
        let name = text(name)?;
        if is_control {
            blob.extend_from_slice(name.as_bytes());
        } else {
            decode(name, &mut blob);
        }
        let length = u16::try_from(blob.len() - start).map_err(|_| BuildError::TooLarge)?;
        let entry = &mut blob[TABLE + id * 8..][..8];
        entry[..4].copy_from_slice(&((start - pool_start) as u32).to_le_bytes());
        entry[4..6].copy_from_slice(&length.to_le_bytes());
        entry[6..].copy_from_slice(&(if is_control { FLAG_CONTROL } else { 0 }).to_le_bytes());
        for (special, _) in specials.iter_mut().zip(names).filter(|(_, n)| *n == name) {
            *special = Some(id as u32);
        }
    }

    let (front, pool) = blob.split_at_mut(pool_start);
    let (header, rest) = front.split_at_mut(TABLE);
    let (table, resolved) = rest.split_at_mut(count * 8);
    let pool = &*pool;
    let bytes_of = |id: u32| token(table, pool, id);

    // Text of the user never becomes a control token, so these are not found.
    let mut index = Index::new(count)?;
    for id in 0..count as u32 {
        if table[id as usize * 8 + 6] == 0 {
            index.insert(id, bytes_of)?;
        }
    }

    for byte in 0..=u8::MAX {
        let id = index
            .find(&[byte], bytes_of)
            .ok_or(BuildError::MissingByte(byte))?;
        header[HEADER + byte as usize * 4..][..4].copy_from_slice(&id.to_le_bytes());
    }

    // Merges of tokens that do not exist can never apply.
    let mut used = 0;
    let mut pair = Vec::new();
    for (rank, merge) in merges.enumerate() {
        if merge.len() > MAX_PAIR {
            return Err(BuildError::BadMerge);
        }
        let (left, right) = text(merge)?.split_once(' ').ok_or(BuildError::BadMerge)?;
        pair.clear();
        decode(left, &mut pair);
        let middle = pair.len();
        decode(right, &mut pair);
        let ids = [&pair[..middle], &pair[middle..], &pair[..]].map(|p| index.find(p, bytes_of));
        if let [Some(left), Some(right), Some(result)] = ids {
            let entry = &mut resolved[used * MERGE..][..MERGE];
            for (place, value) in [left, right, result, rank as u32].into_iter().enumerate() {
                entry[place * 4..][..4].copy_from_slice(&value.to_le_bytes());
            }
            used += 1;
        }
    }
    let (resolved, _) = resolved[..used * MERGE].as_chunks_mut::<MERGE>();
    resolved.sort_unstable_by_key(|entry| {
        let number = |place: usize| {
            u32::from_le_bytes([
                entry[place],
                entry[place + 1],
                entry[place + 2],
                entry[place + 3],
            ])
        };
        (number(0), number(4), number(12))
    });

    let mut special = [0; 4];
    for ((id, found), name) in special.iter_mut().zip(specials).zip(names) {
        *id = found.ok_or(BuildError::MissingToken(name))?;
    }
    let [eot, start_header, end_header, end_of_text] = special;
    let template = match template {
        Template::Llama3 => 1,
        Template::ChatMl => 2,
        Template::Granite => 3,
    };
    let fields = [
        u32::from_le_bytes(MAGIC),
        VERSION,
        template,
        count as u32,
        used as u32,
        pool.len() as u32,
        bos.unwrap_or(eos),
        eos,
        eot,
        start_header,
        end_header,
        end_of_text,
    ];
    for (place, value) in fields.into_iter().enumerate() {
        header[place * 4..][..4].copy_from_slice(&value.to_le_bytes());
    }
    blob.drain(TABLE + count * 8 + used * MERGE..pool_start);
    Ok(blob)
}
