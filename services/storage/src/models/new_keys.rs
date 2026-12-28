//! Puts other keys into the file with the keys. The old ones stay until the new
//! ones are complete on the disk, and one write replaces them.

use alloc::vec::Vec;
use evolos_protocol::{BLOCK, KEY_FILE};

use super::{Home, Models, NOTE, Note, OLD_KEYS, STEP, Stage, count};
use crate::{
    clusters::{self, Change, Clusters, Cursor, Scan, Table},
    fat::{Disk, Entry, FIRST_CLUSTER, Shape},
};

const FOLDER: &[&str] = &["EVOLOS"];
const SLOT: u8 = 0;

pub struct NewKeys {
    content: Vec<u8>,
    first: u32,
    step: Step,
}

enum Step {
    Take(Change),
    /// Finds the clusters of the old file.
    Look(Entry, Scan),
}

impl Models {
    /// The answer follows with [`Models::take_keys_answer`].
    pub fn replace_keys(&mut self, content: Vec<u8>) {
        self.new_keys = Some(content);
        if matches!(self.stage, Stage::Closed | Stage::Refused) {
            self.fail_keys();
        }
    }

    pub fn take_keys_answer(&mut self) -> Option<bool> {
        self.keys_answer.take()
    }

    pub(super) fn fail_keys(&mut self) {
        if self.new_keys.take().is_some() || matches!(self.stage, Stage::Keys(_)) {
            self.keys_answer = Some(false);
        }
    }

    pub(super) fn begin_keys<D: Disk>(
        &mut self,
        home: &mut Home<'_, D>,
        shape: &Shape,
        table: &Table,
        content: Vec<u8>,
    ) -> Stage {
        match take(home, shape, table, content) {
            Some(keys) => Stage::Keys(keys),
            None => self.end_keys(false),
        }
    }

    pub(super) fn work_on_keys<D: Disk>(
        &mut self,
        home: &mut Home<'_, D>,
        shape: &Shape,
        keys: NewKeys,
    ) -> Stage {
        match keys.work(home, shape) {
            Some(Some(keys)) => Stage::Keys(keys),
            Some(None) => self.end_keys(true),
            None => self.end_keys(false),
        }
    }

    /// Clusters that no file uses now are returned next.
    fn end_keys(&mut self, are_copied: bool) -> Stage {
        let line = if are_copied {
            "the disk has new keys"
        } else {
            "the new keys cannot be written"
        };
        self.notes.push(line.into());
        self.keys_answer = Some(are_copied);
        Stage::Begin
    }
}

fn take<D: Disk>(
    home: &mut Home<'_, D>,
    shape: &Shape,
    table: &Table,
    content: Vec<u8>,
) -> Option<NewKeys> {
    let count = count(shape, content.len() as u32);
    let clusters = table.free.choose(count)?;
    let first = clusters.first()?;
    let note = Note {
        slot: SLOT,
        first,
        count,
        sum: table.sum,
    };
    clusters::forget_count(&mut home.disk, home.start)?;
    home.insert(NOTE, note)?;
    Some(NewKeys {
        content,
        first,
        step: Step::Take(Change::take(clusters)),
    })
}

impl NewKeys {
    /// The inner `None` means that the disk has the new keys.
    fn work<D: Disk>(mut self, home: &mut Home<'_, D>, shape: &Shape) -> Option<Option<NewKeys>> {
        let new = (self.first, self.content.len() as u32);
        match &mut self.step {
            Step::Take(change) => {
                let Some(clusters) = change.step(&mut home.disk, shape).ok()? else {
                    return Some(Some(self));
                };
                write(&mut home.disk, shape, &clusters, &self.content)?;
                let Some(old) = shape.look_up(&mut home.disk, FOLDER, KEY_FILE)? else {
                    let added = shape.add_entry(&mut home.disk, FOLDER, KEY_FILE, new);
                    return added.ok().map(|()| None);
                };
                if !old.is_file() {
                    return None;
                }
                // An empty file has no clusters.
                if old.cluster < FIRST_CLUSTER {
                    return shape.replace(&mut home.disk, &old, new).map(|()| None);
                }
                self.step = Step::Look(old, Scan::new(*shape, Some(old.cluster), false));
                Some(Some(self))
            }
            Step::Look(old, scan) => {
                let Some(table) = scan.step(&mut home.disk).ok()? else {
                    return Some(Some(self));
                };
                let count = count(shape, old.bytes);
                if !table.is_complete || table.chain.count() != count {
                    return None;
                }
                let note = Note {
                    slot: SLOT,
                    first: old.cluster,
                    count,
                    sum: table.sum,
                };
                home.insert(OLD_KEYS, note)?;
                shape.replace(&mut home.disk, old, new).map(|()| None)
            }
        }
    }
}

/// Writes the file and reads it back.
fn write<D: Disk>(disk: &mut D, shape: &Shape, clusters: &Clusters, content: &[u8]) -> Option<()> {
    let mut whole = content.to_vec();
    whole.resize(content.len().next_multiple_of(BLOCK), 0);
    let mut parts = Vec::new();
    let (mut cursor, mut left) = (Cursor::new(clusters), &whole[..]);
    while !left.is_empty() {
        let most = left.len().min(STEP) / BLOCK;
        let (block, blocks) = cursor.take(clusters, shape, most)?;
        let (part, rest) = left.split_at(blocks * BLOCK);
        disk.write_many(block, part)?;
        parts.push((block, part));
        left = rest;
    }
    disk.flush()?;
    let mut parts = parts.into_iter();
    let is_written = parts
        .all(|(block, part)| disk.read_many(block, part.len() / BLOCK).as_deref() == Some(part));
    is_written.then_some(())
}

/// After new keys replaced the old ones, the note has to name the clusters of
/// the old ones.
pub fn settle<D: Disk>(home: &mut Home<'_, D>, shape: &Shape) -> Option<()> {
    let Some(note) = home.note().filter(|note| note.slot == SLOT) else {
        return Some(());
    };
    let entry = shape.look_up(&mut home.disk, FOLDER, KEY_FILE)?;
    let is_replaced = entry.is_some_and(|entry| entry.cluster == note.first);
    home.change(|own| {
        let old = own.remove(OLD_KEYS);
        if is_replaced {
            own.remove(NOTE);
            own.extend(old.map(|old| (NOTE.into(), old)));
        }
    })
}

#[cfg(test)]
mod tests;
