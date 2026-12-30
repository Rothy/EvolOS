//! Puts other keys into the file with the keys. The old ones stay until the new
//! ones are complete on the disk, and one write replaces them. Before EvolOS
//! itself changes the file, a second file gets what is in it.

use alloc::vec::Vec;
use evolos_protocol::{BLOCK, KEY_FILE, MAX_KEY_FILE, OLD_KEY_FILE};
use evolos_saved::checksum;

use super::{Home, Models, NOTE, Note, OLD_KEYS, STEP, Stage, count};
use crate::{
    Watched,
    clusters::{self, Change, Clusters, Cursor, Scan, Table},
    fat::{Disk, Entry, FIRST_CLUSTER, Shape, read_file},
};

const FOLDER: &[&str] = &["EVOLOS"];
const SLOT: u8 = 0;

/// Whose keys they are, and who hears of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asker {
    /// They come from another disk.
    Person,
    /// The cell `keys` changed the file.
    Keys {
        /// The checksum of the file that it changed.
        base: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Saved,
    Failed,
    /// The disk has another file than the one that was changed.
    Changed,
}

pub struct Wish {
    asker: Asker,
    content: Vec<u8>,
    is_backed_up: bool,
}

pub struct NewKeys {
    wish: Wish,
    /// It is written before the wish.
    backup: Option<Vec<u8>>,
    first: u32,
    step: Step,
}

enum Step {
    Take(Change),
    /// Finds the clusters of the old file.
    Look(Entry, Scan),
}

impl Models {
    /// The answer follows with [`Models::take_keys_answers`]. A newer wish
    /// replaces the one before.
    pub fn replace_keys(&mut self, asker: Asker, content: Vec<u8>) {
        let is_same = |wish: &Wish| matches!(wish.asker, Asker::Person) == (asker == Asker::Person);
        self.new_keys.retain(|wish| !is_same(wish));
        self.new_keys.push(Wish {
            asker,
            content,
            is_backed_up: false,
        });
        if matches!(self.stage, Stage::Closed | Stage::Refused) {
            self.fail_keys();
        }
    }

    pub fn take_keys_answers(&mut self) -> Vec<(Asker, Outcome)> {
        core::mem::take(&mut self.keys_answers)
    }

    pub(super) fn fail_keys(&mut self) {
        let waiting = core::mem::take(&mut self.new_keys);
        let mut askers: Vec<_> = waiting.into_iter().map(|wish| wish.asker).collect();
        if let Stage::Keys(keys) = &self.stage {
            askers.push(keys.wish.asker);
        }
        let failed = askers.into_iter().map(|asker| (asker, Outcome::Failed));
        self.keys_answers.extend(failed);
    }

    pub(super) fn begin_keys<D: Disk>(
        &mut self,
        home: &mut Home<'_, D>,
        shape: &Shape,
        table: &Table,
        wish: Wish,
    ) -> Stage {
        let asker = wish.asker;
        let backup = match backup(home, shape, &wish) {
            Ok(backup) => backup,
            Err(outcome) => return self.end_keys(asker, outcome),
        };
        match take(home, shape, table, wish, backup) {
            Some(keys) => Stage::Keys(keys),
            None => self.end_keys(asker, Outcome::Failed),
        }
    }

    pub(super) fn work_on_keys<D: Disk>(
        &mut self,
        home: &mut Home<'_, D>,
        shape: &Shape,
        keys: NewKeys,
    ) -> Stage {
        let asker = keys.wish.asker;
        match keys.work(home, shape) {
            Some(Work::Goes(keys)) => Stage::Keys(keys),
            Some(Work::Done(mut wish, true)) => {
                wish.is_backed_up = true;
                self.new_keys.insert(0, wish);
                Stage::Begin
            }
            Some(Work::Done(_, false)) => self.end_keys(asker, Outcome::Saved),
            None => self.end_keys(asker, Outcome::Failed),
        }
    }

    /// Clusters that no file uses now are returned next.
    fn end_keys(&mut self, asker: Asker, outcome: Outcome) -> Stage {
        let line = match outcome {
            Outcome::Saved => "the disk has new keys",
            Outcome::Failed => "the new keys cannot be written",
            Outcome::Changed => "the disk has other keys than those that were changed",
        };
        self.notes.push(line.into());
        self.keys_answers.push((asker, outcome));
        Stage::Begin
    }
}

/// What the second file gets now, if anything.
fn backup<D: Disk>(
    home: &mut Home<'_, D>,
    shape: &Shape,
    wish: &Wish,
) -> Result<Option<Vec<u8>>, Outcome> {
    let Asker::Keys { base } = wish.asker else {
        return Ok(None);
    };
    let mut disk = Watched {
        disk: &mut home.disk,
        has_failed: false,
    };
    let file = read_file(&mut disk, home.start, KEY_FILE, MAX_KEY_FILE);
    let entry = shape.look_up(&mut disk, FOLDER, KEY_FILE);
    let entry = entry.filter(|_| !disk.has_failed);
    let is_there = entry.ok_or(Outcome::Failed)?.is_some();
    let file = file.transpose().map_err(|_| Outcome::Changed)?;
    // Something is there that cannot be read, and it is not lost for that.
    if is_there != file.is_some() {
        return Err(Outcome::Failed);
    }
    let file = file.unwrap_or_default();
    if checksum(&[&file]) != base {
        return Err(Outcome::Changed);
    }
    Ok(Some(file).filter(|file| !file.is_empty() && !wish.is_backed_up))
}

fn take<D: Disk>(
    home: &mut Home<'_, D>,
    shape: &Shape,
    table: &Table,
    wish: Wish,
    backup: Option<Vec<u8>>,
) -> Option<NewKeys> {
    let content = backup.as_ref().unwrap_or(&wish.content);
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
        wish,
        backup,
        first,
        step: Step::Take(Change::take(clusters)),
    })
}

enum Work {
    Goes(NewKeys),
    /// The disk has the file, and it was the second one or not.
    Done(Wish, bool),
}

impl NewKeys {
    fn done(self) -> Work {
        Work::Done(self.wish, self.backup.is_some())
    }

    fn work<D: Disk>(mut self, home: &mut Home<'_, D>, shape: &Shape) -> Option<Work> {
        let (name, content) = match &self.backup {
            Some(old) => (OLD_KEY_FILE, old),
            None => (KEY_FILE, &self.wish.content),
        };
        let new = (self.first, content.len() as u32);
        match &mut self.step {
            Step::Take(change) => {
                let Some(clusters) = change.step(&mut home.disk, shape).ok()? else {
                    return Some(Work::Goes(self));
                };
                write(&mut home.disk, shape, &clusters, content)?;
                let Some(old) = shape.look_up(&mut home.disk, FOLDER, name)? else {
                    let added = shape.add_entry(&mut home.disk, FOLDER, name, new);
                    return added.ok().map(|()| self.done());
                };
                if !old.is_file() {
                    return None;
                }
                // An empty file has no clusters.
                if old.cluster < FIRST_CLUSTER {
                    shape.replace(&mut home.disk, &old, new)?;
                    return Some(self.done());
                }
                self.step = Step::Look(old, Scan::new(*shape, Some(old.cluster), false));
                Some(Work::Goes(self))
            }
            Step::Look(old, scan) => {
                let Some(table) = scan.step(&mut home.disk).ok()? else {
                    return Some(Work::Goes(self));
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
                shape.replace(&mut home.disk, old, new)?;
                Some(self.done())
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
    let mut is_replaced = false;
    for name in [KEY_FILE, OLD_KEY_FILE] {
        let entry = shape.look_up(&mut home.disk, FOLDER, name)?;
        is_replaced |= entry.is_some_and(|entry| entry.cluster == note.first);
    }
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
