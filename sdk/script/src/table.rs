//! Names or keys with their values, in the order in which they came.

use alloc::vec::Vec;
use core::mem;

use crate::value::Value;

/// Up to here, looking through all of them is faster than an index.
const WITHOUT_INDEX: usize = 8;
const FREE: u32 = u32::MAX;

#[derive(Clone, Default)]
pub struct Table {
    /// Removed entries leave a gap, so that a loop over them goes on.
    entries: Vec<Option<(Value, Value)>>,
    /// Places in `entries`, at the hash of the key or behind it.
    index: Vec<u32>,
    len: usize,
    /// Objects list whole numbers first.
    has_numbers: bool,
    /// The place that each entry had at first. Empty until gaps were closed.
    serials: Vec<u32>,
}

impl Table {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn bytes(&self) -> usize {
        self.entries.capacity() * mem::size_of::<Option<(Value, Value)>>()
            + (self.index.capacity() + self.serials.capacity()) * 4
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
        let place = match self.serials.is_empty() {
            true => serial,
            false => self
                .serials
                .partition_point(|known| (*known as usize) < serial),
        };
        let rest = self.entries.get(place..)?;
        rest.iter().enumerate().find_map(|(skipped, entry)| {
            let (key, value) = entry.as_ref()?;
            let found = place + skipped;
            let serial = self.serials.get(found).map_or(found, |at| *at as usize);
            Some((serial + 1, key, value))
        })
    }

    /// The entries of an object as JavaScript lists them.
    pub fn listed(&self) -> Vec<(Value, Value)> {
        let mut all: Vec<_> = self.entries.iter().flatten().cloned().collect();
        if self.has_numbers {
            // Stable, so everything else keeps its order.
            all.sort_by_key(|(key, _)| whole(key).unwrap_or(u32::MAX));
        }
        all
    }

    pub fn get(&self, key: &Value) -> Option<&Value> {
        let place = self.find(key)?;
        self.entries[place].as_ref().map(|(_, value)| value)
    }

    /// The value of an object, for a name that is no [`Value`] yet.
    pub fn get_name(&self, name: &str) -> Option<&Value> {
        if self.index.is_empty() {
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
        if let Some(last) = self.serials.last() {
            self.serials.push(last + 1);
        }
        self.entries.push(Some((key, value)));
        self.len += 1;
        if self.entries.len() > WITHOUT_INDEX && self.entries.len() * 2 > self.index.len() {
            self.rebuild();
        } else if !self.index.is_empty() {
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
        true
    }

    fn find(&self, key: &Value) -> Option<usize> {
        if self.index.is_empty() {
            return self
                .entries
                .iter()
                .position(|entry| entry.as_ref().is_some_and(|(known, _)| known.is_key(key)));
        }
        let mask = self.index.len() - 1;
        let mut at = hash(key) as usize & mask;
        loop {
            let place = self.index[at];
            if place == FREE {
                return None;
            }
            let entry = &self.entries[place as usize];
            if entry.as_ref().is_some_and(|(known, _)| known.is_key(key)) {
                return Some(place as usize);
            }
            at = (at + 1) & mask;
        }
    }

    fn enter(&mut self, hash: u32, place: usize) {
        let mask = self.index.len() - 1;
        let mut at = hash as usize & mask;
        while self.index[at] != FREE {
            at = (at + 1) & mask;
        }
        self.index[at] = place as u32;
    }

    /// Closes the gaps if there are many, and makes a larger index. At most
    /// half of it is used.
    fn rebuild(&mut self) {
        if self.len * 2 < self.entries.len() {
            let serials = &self.serials;
            self.serials = (0..self.entries.len())
                .filter(|place| self.entries[*place].is_some())
                .map(|place| serials.get(place).copied().unwrap_or(place as u32))
                .collect();
            self.entries.retain(Option::is_some);
        }
        let size = (self.entries.len().max(WITHOUT_INDEX) * 4).next_power_of_two();
        self.index = alloc::vec![FREE; size];
        for place in 0..self.entries.len() {
            if let Some((key, _)) = &self.entries[place] {
                self.enter(hash(key), place);
            }
        }
    }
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
