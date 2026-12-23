use alloc::vec::Vec;
use core::ops::{Index, IndexMut};

/// Position in a [`Slab`] plus a generation, so that a stale number never
/// reaches the entry that took its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Id {
    index: u32,
    generation: u32,
}

pub struct Slab<T> {
    entries: Vec<(u32, Option<T>)>,
    free: Vec<u32>,
}

impl<T> Slab<T> {
    pub const fn new() -> Self {
        Slab {
            entries: Vec::new(),
            free: Vec::new(),
        }
    }

    pub fn insert(&mut self, value: T) -> Id {
        let index = self.free.pop().unwrap_or_else(|| {
            self.entries.push((0, None));
            self.entries.len() as u32 - 1
        });
        let entry = &mut self.entries[index as usize];
        entry.1 = Some(value);
        Id {
            index,
            generation: entry.0,
        }
    }

    pub fn remove(&mut self, id: Id) -> T {
        let entry = &mut self.entries[id.index as usize];
        assert_eq!(entry.0, id.generation, "stale id");
        let value = entry.1.take().expect("empty entry");
        entry.0 = entry.0.wrapping_add(1);
        self.free.push(id.index);
        value
    }

    pub fn iter(&self) -> impl Iterator<Item = (Id, &T)> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(index, (generation, value))| {
                let id = Id {
                    index: index as u32,
                    generation: *generation,
                };
                value.as_ref().map(|value| (id, value))
            })
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.entries.iter_mut().filter_map(|entry| entry.1.as_mut())
    }
}

impl<T> Index<Id> for Slab<T> {
    type Output = T;

    fn index(&self, id: Id) -> &T {
        let entry = &self.entries[id.index as usize];
        assert_eq!(entry.0, id.generation, "stale id");
        entry.1.as_ref().expect("empty entry")
    }
}

impl<T> IndexMut<Id> for Slab<T> {
    fn index_mut(&mut self, id: Id) -> &mut T {
        let entry = &mut self.entries[id.index as usize];
        assert_eq!(entry.0, id.generation, "stale id");
        entry.1.as_mut().expect("empty entry")
    }
}
