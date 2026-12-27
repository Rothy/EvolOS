//! Names or keys with their values, in the order in which they came.

use alloc::{boxed::Box, vec::Vec};
use core::{cell::Cell, mem};

use crate::value::{SEARCHED, Value};

/// Up to here, looking through all of them is faster than an index.
const WITHOUT_INDEX: usize = 8;
/// The first places for entries.
const FIRST: usize = 2;
const FREE: u32 = u32::MAX;
const ENTRY: usize = mem::size_of::<Option<(Value, Value)>>();
/// Keys that are looked at before that counts as work of its own.
const PROBES: usize = 8;

#[derive(Clone, Default)]
pub struct Table {
    /// Removed entries leave a gap, so that a loop over them goes on.
    entries: Vec<Option<(Value, Value)>>,
    /// Only for many entries, because most objects are small.
    far: Option<Box<Far>>,
    len: u32,
    /// Objects list whole numbers first.
    has_numbers: bool,
    /// Steps for gaps and for keys that got in the way, until somebody pays.
    work: Cell<u32>,
}

#[derive(Clone, Default)]
struct Far {
    /// Places in the entries, at the hash of the key or behind it.
    index: Vec<u32>,
    /// The place that each entry had at first. Empty until gaps were closed.
    serials: Vec<u32>,
}

impl Table {
    pub fn len(&self) -> usize {
        self.len as usize
    }

    pub fn bytes(&self) -> usize {
        let far = self.far.as_ref().map_or(0, |far| {
            mem::size_of::<Far>() + (far.index.capacity() + far.serials.capacity()) * 4
        });
        self.entries.capacity() * ENTRY + far
    }

    /// How much larger one more entry can make it.
    pub fn growth(&self) -> usize {
        let (len, places) = (self.entries.len(), self.entries.capacity());
        let entries = if len == places { places.max(FIRST) } else { 0 };
        let index = if self.needs_index(len + 1) {
            index_size(len + 1)
        } else {
            0
        };
        entries * ENTRY + index * 4
    }

    fn index(&self) -> &[u32] {
        self.far.as_ref().map_or(&[], |far| &far.index)
    }

    fn serials(&self) -> &[u32] {
        self.far.as_ref().map_or(&[], |far| &far.serials)
    }

    /// Whether so many entries need a larger index.
    fn needs_index(&self, entries: usize) -> bool {
        entries > WITHOUT_INDEX && entries * 2 > self.index().len()
    }

    /// The steps that nobody paid for yet.
    pub fn take_work(&self) -> usize {
        self.work.take() as usize
    }

    fn worked(&self, steps: usize) {
        self.work.set(self.work.get().saturating_add(steps as u32));
    }

    pub fn entries(&self) -> impl Iterator<Item = (&Value, &Value)> {
        self.entries
            .iter()
            .flatten()
            .map(|(key, value)| (key, value))
    }

    pub fn into_entries(self) -> impl Iterator<Item = (Value, Value)> {
        self.entries.into_iter().flatten()
    }

    /// The next entry at or behind a place, and the place after it. Stays
    /// right if entries come or go in between.
    pub fn after(&self, serial: usize) -> Option<(usize, &Value, &Value)> {
        let place = match self.serials().is_empty() {
            true => serial,
            false => self
                .serials()
                .partition_point(|known| (*known as usize) < serial),
        };
        let rest = self.entries.get(place..)?;
        rest.iter().enumerate().find_map(|(skipped, entry)| {
            let (key, value) = entry.as_ref()?;
            self.worked(skipped / SEARCHED);
            let found = place + skipped;
            let serial = self.serials().get(found).map_or(found, |at| *at as usize);
            Some((serial + 1, key, value))
        })
    }

    /// The steps for [`Table::listed`].
    pub fn work_to_list(&self) -> usize {
        let rounds = self.len().checked_ilog2().unwrap_or(0) as usize;
        self.entries.len() / 2
            + if self.has_numbers {
                self.len() * rounds / 4
            } else {
                0
            }
    }

    /// The entries of an object as JavaScript lists them.
    pub fn listed(&self) -> Vec<(Value, Value)> {
        let mut all: Vec<_> = self.entries.iter().flatten().cloned().collect();
        if self.has_numbers {
            // Stable, so everything else keeps its order.
            all.sort_by_cached_key(|(key, _)| whole(key).unwrap_or(u32::MAX));
        }
        all
    }

    pub fn get(&self, key: &Value) -> Option<&Value> {
        let place = self.find(key)?;
        self.entries[place].as_ref().map(|(_, value)| value)
    }

    /// The value of an object, for a name that is no [`Value`] yet.
    pub fn get_name(&self, name: &str) -> Option<&Value> {
        if self.far.is_none() {
            let mut entries = self.entries.iter().flatten();
            let found = entries.find(|(key, _)| key.as_text() == Some(name));
            return found.map(|(_, value)| value);
        }
        self.get(&Value::new_text(name))
    }

    pub fn set(&mut self, key: Value, value: Value) {
        if let Some(place) = self.find(&key) {
            if let Some(entry) = &mut self.entries[place] {
                entry.1 = value;
            }
            return;
        }
        self.has_numbers |= whole(&key).is_some();
        let hash = hash(&key);
        if let Some(far) = &mut self.far
            && let Some(last) = far.serials.last()
        {
            far.serials.push(last + 1);
        }
        if self.entries.len() == self.entries.capacity() {
            self.entries.reserve_exact(self.entries.len().max(FIRST));
        }
        self.entries.push(Some((key, value)));
        self.len += 1;
        if self.needs_index(self.entries.len()) {
            self.rebuild();
        } else if self.far.is_some() {
            let place = self.entries.len() - 1;
            self.enter(hash, place);
        }
    }

    pub fn remove(&mut self, key: &Value) -> bool {
        let Some(place) = self.find(key) else {
            return false;
        };
        self.entries[place] = None;
        self.len -= 1;
        // Without any entry nothing would say where a loop goes on.
        if self.len > 0 && self.far.is_some() && self.len() * 4 < self.entries.len() {
            self.rebuild();
        }
        true
    }

    fn find(&self, key: &Value) -> Option<usize> {
        let index = self.index();
        if index.is_empty() {
            return self
                .entries
                .iter()
                .position(|entry| entry.as_ref().is_some_and(|(known, _)| known.is_key(key)));
        }
        let mask = index.len() - 1;
        let mut at = hash(key) as usize & mask;
        let mut work = 0;
        let found = loop {
            let place = index[at];
            if place == FREE {
                break None;
            }
            if let Some((known, _)) = &self.entries[place as usize] {
                if known.is_key(key) {
                    break Some(place as usize);
                }
                if let (Value::Text(known), Value::Text(key)) = (known, key)
                    && known.hash() == key.hash()
                {
                    work += known.work_to_compare(key);
                }
            }
            work += 1;
            at = (at + 1) & mask;
        };
        if work > PROBES {
            self.worked(work);
        }
        found
    }

    fn enter(&mut self, hash: u32, place: usize) {
        let Some(far) = &mut self.far else {
            return;
        };
        let mask = far.index.len() - 1;
        let mut at = hash as usize & mask;
        let mut work = 0;
        while far.index[at] != FREE {
            work += 1;
            at = (at + 1) & mask;
        }
        far.index[at] = place as u32;
        if work > PROBES {
            self.worked(work / PROBES);
        }
    }

    /// Closes the gaps if there are many, and makes a larger index. At most
    /// half of it is used.
    fn rebuild(&mut self) {
        let mut far = self.far.take().unwrap_or_default();
        if self.len() * 2 < self.entries.len() {
            let serials = &far.serials;
            far.serials = (0..self.entries.len())
                .filter(|place| self.entries[*place].is_some())
                .map(|place| serials.get(place).copied().unwrap_or(place as u32))
                .collect();
            self.entries.retain(Option::is_some);
            self.entries.shrink_to_fit();
        }
        far.index = alloc::vec![FREE; index_size(self.entries.len())];
        self.far = Some(far);
        for place in 0..self.entries.len() {
            if let Some((key, _)) = &self.entries[place] {
                self.enter(hash(key), place);
            }
        }
    }
}

fn index_size(entries: usize) -> usize {
    (entries.max(WITHOUT_INDEX) * 4).next_power_of_two()
}

/// The key as a whole number, if it is written like one.
fn whole(key: &Value) -> Option<u32> {
    let text = key.as_text()?.as_bytes();
    let plain = matches!(text, [b'0'] | [b'1'..=b'9', ..]) && text.len() < 10;
    if !plain {
        return None;
    }
    text.iter().try_fold(0_u32, |number, digit| {
        digit
            .is_ascii_digit()
            .then(|| number * 10 + u32::from(digit - b'0'))
    })
}

fn hash(key: &Value) -> u32 {
    let bits = match key {
        Value::Text(text) => return text.hash(),
        // Zero and minus zero are the same key.
        Value::Number(number) if number.is_nan() => 5,
        Value::Number(number) => (*number + 0.0).to_bits(),
        Value::Flag(flag) => u64::from(*flag) + 1,
        Value::Undefined => 3,
        Value::Null => 4,
        other => other.address() as u64,
    };
    ((bits ^ (bits >> 32)).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as u32
}
