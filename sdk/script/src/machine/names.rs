//! The names that programs share with the view, and their values at a moment.

use alloc::{format, rc::Rc, string::String, vec::Vec};

use super::Machine;
use crate::{
    code::{Module, UNKNOWN},
    copy::Copier,
    heap::Heap,
    limits::{Limits, Result, TOO_LARGE, TOO_LONG, fail},
    prelude,
    value::Value,
};

pub struct Name {
    pub name: Rc<str>,
    pub value: Value,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// A function of the prelude.
    Hidden,
    /// From the view.
    Value,
    /// Declared by the program with `let`.
    Variable,
    /// Functions, constants and abilities.
    Constant,
}

/// The values at one moment. Independent of everything that happens later.
pub struct Snapshot {
    heap: Rc<Heap>,
    /// With their places in the machine.
    values: Vec<(usize, Value)>,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        self.values.clear();
        self.heap.free();
    }
}

/// Copies what is not from this machine.
pub fn adopt(limits: &mut Limits, value: &Value) -> Result {
    if value.shared().is_none() && !matches!(value, Value::Text(_)) {
        return Ok(value.clone());
    }
    copied(limits, value, |heap| Copier::new(heap, true))
}

/// A copy that the program pays for.
pub fn copied(limits: &mut Limits, value: &Value, copier: fn(&Rc<Heap>) -> Copier) -> Result {
    try_to_copy(limits, value, copier).or_else(|_| {
        limits.collect()?;
        try_to_copy(limits, value, copier)
    })
}

fn try_to_copy(limits: &mut Limits, value: &Value, copier: fn(&Rc<Heap>) -> Copier) -> Result {
    let mut copier = copier(&limits.heap);
    copier.left = limits.steps as usize;
    let copied = copier.copy(value);
    let left = copier.left;
    drop(copier);
    limits.steps = left as u32;
    copied.ok_or(if left == 0 { TOO_LONG } else { TOO_LARGE })
}

impl Machine {
    pub(super) fn find_name(&self, name: &str) -> Option<usize> {
        let mut names = self.names.iter();
        names.position(|known| known.kind != Kind::Hidden && *known.name == *name)
    }

    /// Lets a module know where the names are that it uses.
    pub(super) fn link(&self, module: &Module) {
        for global in &module.globals {
            let place = match module.is_hidden {
                true => prelude::NAMES
                    .iter()
                    .position(|name| **name == *global.name),
                false => self.find_name(&global.name),
            };
            let place = place.map_or(UNKNOWN, |place| place as u32);
            global.place.set(place);
        }
        module.machine.set(self.id);
    }

    pub(super) fn set_global(&mut self, module: &Module, index: usize, value: Value) -> Result<()> {
        let global = &module.globals[index];
        let Some(known) = self.names.get_mut(global.place.get() as usize) else {
            return fail(format!(
                "{} is not defined. Add it to the values, or declare it with let.",
                global.name
            ));
        };
        if known.kind == Kind::Constant {
            return fail(format!(
                "{} cannot be changed. Take another name.",
                global.name
            ));
        }
        known.value = value;
        Ok(())
    }

    /// What a program writes where it declares a name.
    pub(super) fn first_global(&mut self, module: &Module, index: usize, value: Value) {
        let place = module.globals[index].place.get();
        if let Some(known) = self.names.get_mut(place as usize)
            // The view decides how its values begin.
            && known.kind != Kind::Value
        {
            known.value = value;
        }
    }

    /// The values the machine began with, as they are now.
    pub fn values(&self) -> Vec<(String, Value)> {
        let values = self.names.iter().filter(|name| name.kind == Kind::Value);
        values
            .map(|name| (String::from(&*name.name), name.value.clone()))
            .collect()
    }

    /// Also holds the constants of the program, because lists in them change.
    pub fn snapshot(&self) -> Snapshot {
        let heap = Heap::new(usize::MAX);
        let mut copier = Copier::new(&heap, false);
        let names = self.names.iter().enumerate();
        let values = names
            .filter(|(_, name)| name.kind != Kind::Hidden)
            .filter_map(|(place, name)| Some((place, copier.copy(&name.value)?)))
            .collect();
        drop(copier);
        Snapshot { heap, values }
    }

    pub fn restore(&mut self, to: &Snapshot) {
        for (place, _) in &to.values {
            if let Some(name) = self.names.get_mut(*place) {
                name.value = Value::Undefined;
            }
        }
        self.limits.heap.search();
        let mut copier = Copier::new(&self.limits.heap, false);
        for (place, value) in &to.values {
            if let Some(name) = self.names.get_mut(*place) {
                name.value = copier.copy_all(value);
            }
        }
    }

    /// Whether anything is different from the snapshot, also deep inside.
    pub fn changed(&self, since: &Snapshot) -> bool {
        since.values.iter().any(|(place, before)| {
            let now = self.names.get(*place);
            now.is_none_or(|name| !name.value.equal(before))
        })
    }
}
