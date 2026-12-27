//! The memory of one machine: counts it, and finds what only holds itself.

use alloc::{
    rc::{Rc, Weak},
    vec::Vec,
};
use core::{
    cell::{Cell, RefCell},
    fmt, mem,
};

use crate::{
    code::Module,
    table::Table,
    value::{Callable, Function, Value},
};

/// Nothing is searched while there are fewer lists and objects than this.
const FIRST_SEARCH: usize = 4096;
/// The steps that can wait until the next safe moment.
const MOST_WORK: usize = 1000;

#[derive(Debug)]
pub struct Heap {
    live: Cell<usize>,
    limit: usize,
    tracked: RefCell<Vec<Weak<Shared>>>,
    /// The next search takes place when there are so many.
    next_search: Cell<usize>,
    /// Steps that nobody could foresee and nobody paid for yet.
    work: Cell<usize>,
}

impl Heap {
    pub fn new(limit: usize) -> Rc<Self> {
        Rc::new(Heap {
            live: Cell::new(0),
            limit,
            tracked: RefCell::new(Vec::new()),
            next_search: Cell::new(FIRST_SEARCH),
            work: Cell::new(0),
        })
    }

    pub fn take(&self, bytes: usize) {
        self.live.set(self.live.get() + bytes);
    }

    pub fn give(&self, bytes: usize) {
        self.live.set(self.live.get().saturating_sub(bytes));
    }

    /// Whether so many more bytes fit.
    pub fn has_room(&self, bytes: usize) -> bool {
        self.live.get().saturating_add(bytes) <= self.limit
    }

    pub fn take_work(&self) -> usize {
        self.work.take()
    }

    /// Whether [`Heap::search`] should be called at the next safe moment.
    pub fn needs_search(&self) -> bool {
        self.live.get() > self.limit
            || self.work.get() > MOST_WORK
            || self.tracked.borrow().len() >= self.next_search.get()
    }

    /// How many more bytes fit.
    pub fn room(&self) -> usize {
        self.limit.saturating_sub(self.live.get())
    }

    /// Searches in any case, for the end of a machine.
    pub fn free(&self) {
        self.next_search.set(0);
        self.search();
    }

    /// Frees what nothing outside can reach. Whatever is held from outside,
    /// also by the stack of a running program, has more owners than there are
    /// inside. Nothing may be borrowed while this runs. Returns how
    /// many steps that took.
    pub fn search(&self) -> usize {
        let mut tracked = self.tracked.borrow_mut();
        let known = tracked.len();
        tracked.retain(|item| item.strong_count() > 0);
        // Most of it went without a search.
        if self.has_room(0) && tracked.len() < self.next_search.get() / 2 {
            return known / 8;
        }
        let items: Vec<Rc<Shared>> = tracked.iter().filter_map(Weak::upgrade).collect();
        for (index, item) in items.iter().enumerate() {
            item.mark.set(index as u32);
        }
        let place = |item: &Rc<Shared>| {
            let index = item.mark.get() as usize;
            items
                .get(index)
                .is_some_and(|known| Rc::ptr_eq(known, item))
                .then_some(index)
        };
        let mut inside = alloc::vec![0_usize; items.len()];
        for item in &items {
            item.body.borrow().each_inside(&mut |inner| {
                if let Some(index) = place(inner) {
                    inside[index] += 1;
                }
            });
        }
        let mut reached: Vec<bool> = items
            .iter()
            .zip(&inside)
            .map(|(item, inside)| Rc::strong_count(item) - 1 > *inside)
            .collect();
        let mut waiting: Vec<usize> = (0..items.len()).filter(|index| reached[*index]).collect();
        while let Some(index) = waiting.pop() {
            items[index].body.borrow().each_inside(&mut |inner| {
                if let Some(index) = place(inner)
                    && !reached[index]
                {
                    reached[index] = true;
                    waiting.push(index);
                }
            });
        }
        let bytes: usize = items.iter().map(|item| item.counted.get()).sum();
        let steps = known / 8 + items.len() * 3 + bytes / 128;
        let mut lost = Vec::new();
        for (item, reached) in items.iter().zip(&reached) {
            if !reached {
                item.change(|body| lost.push(mem::replace(body, Body::Nothing)));
            }
        }
        drop(items);
        tracked.retain(|item| item.strong_count() > 0);
        self.next_search.set((tracked.len() * 2).max(FIRST_SEARCH));
        // Whatever is dropped now can give memory back.
        drop(tracked);
        drop(lost);
        steps
    }
}

impl fmt::Debug for Shared {
    /// Without the content, which can hold itself.
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("..")
    }
}

/// Something that several values can hold.
pub struct Shared {
    /// Not there for values from outside of the machine.
    heap: Option<Rc<Heap>>,
    counted: Cell<usize>,
    mark: Cell<u32>,
    pub frozen: Cell<bool>,
    pub body: RefCell<Body>,
}

#[derive(Default)]
pub enum Body {
    #[default]
    Nothing,
    List(Vec<Value>),
    /// An object, a `Map` or a `Set`.
    Table(Table),
    Closure {
        module: Rc<Module>,
        code: u32,
        captured: Vec<Rc<Shared>>,
    },
    /// A variable that a closure uses.
    Variable(Value),
}

const SHARED_BYTES: usize = mem::size_of::<Shared>() + 16;

impl Shared {
    pub fn new(heap: Option<&Rc<Heap>>, body: Body) -> Rc<Self> {
        let bytes = SHARED_BYTES + body.bytes();
        let shared = Rc::new(Shared {
            heap: heap.cloned(),
            counted: Cell::new(bytes),
            mark: Cell::new(u32::MAX),
            frozen: Cell::new(false),
            body: RefCell::new(body),
        });
        if let Some(heap) = heap {
            heap.take(bytes);
            heap.tracked.borrow_mut().push(Rc::downgrade(&shared));
        }
        shared
    }

    pub fn is_of(&self, heap: &Rc<Heap>) -> bool {
        self.heap.as_ref().is_some_and(|own| Rc::ptr_eq(own, heap))
    }

    /// Changes the content and counts it again.
    pub fn change<R>(&self, change: impl FnOnce(&mut Body) -> R) -> R {
        let mut body = self.body.borrow_mut();
        let result = change(&mut body);
        let bytes = SHARED_BYTES + body.bytes();
        let before = self.counted.replace(bytes);
        if let Some(heap) = &self.heap
            && bytes != before
        {
            heap.take(bytes);
            heap.give(before);
        }
        result
    }

    /// Changes a list and counts it again. `None` if this is no list.
    pub fn change_list<R>(&self, change: impl FnOnce(&mut Vec<Value>) -> R) -> Option<R> {
        self.change(|body| match body {
            Body::List(items) => Some(change(items)),
            _ => None,
        })
    }

    pub fn change_table<R>(&self, change: impl FnOnce(&mut Table) -> R) -> Option<R> {
        self.change(|body| match body {
            Body::Table(table) => {
                let result = change(table);
                self.wait_with(table);
                Some(result)
            }
            _ => None,
        })
    }

    fn wait_with(&self, table: &Table) {
        let work = table.take_work();
        if work > 0
            && let Some(heap) = &self.heap
        {
            heap.work.set(heap.work.get() + work);
        }
    }

    /// How much larger one more value can make it.
    pub fn growth(&self) -> usize {
        match &*self.body.borrow() {
            Body::List(items) if items.len() == items.capacity() => {
                items.len().max(4) * mem::size_of::<Value>()
            }
            Body::Table(table) => table.growth(),
            _ => 0,
        }
    }

    /// How many values a list has, and how many it could have.
    pub fn places(&self) -> (usize, usize) {
        match &*self.body.borrow() {
            Body::List(items) => (items.len(), items.capacity()),
            _ => (0, 0),
        }
    }

    pub fn with_list<R>(&self, look: impl FnOnce(&[Value]) -> R) -> R {
        match &*self.body.borrow() {
            Body::List(items) => look(items),
            _ => look(&[]),
        }
    }

    pub fn with_table<R>(&self, look: impl FnOnce(&Table) -> R) -> R {
        match &*self.body.borrow() {
            Body::Table(table) => {
                let result = look(table);
                self.wait_with(table);
                result
            }
            _ => look(&Table::default()),
        }
    }
}

impl Drop for Shared {
    /// Takes nested content apart without recursion, because the stack of a
    /// cell is small.
    fn drop(&mut self) {
        if let Some(heap) = &self.heap {
            heap.give(self.counted.get());
        }
        let mut waiting = Vec::new();
        self.body.get_mut().take_inside(&mut waiting);
        while let Some(item) = waiting.pop() {
            if Rc::strong_count(&item) == 1
                && let Ok(mut body) = item.body.try_borrow_mut()
            {
                body.take_inside(&mut waiting);
            }
        }
    }
}

impl Body {
    fn bytes(&self) -> usize {
        match self {
            Body::Nothing | Body::Variable(_) => 0,
            Body::List(items) => items.capacity() * mem::size_of::<Value>(),
            Body::Table(table) => table.bytes(),
            Body::Closure { captured, .. } => captured.capacity() * 8,
        }
    }

    fn each_inside(&self, found: &mut dyn FnMut(&Rc<Shared>)) {
        match self {
            Body::Nothing => {}
            Body::List(items) => items.iter().filter_map(Value::shared).for_each(found),
            Body::Table(table) => table
                .entries()
                .flat_map(|(key, value)| [key, value])
                .filter_map(Value::shared)
                .for_each(found),
            Body::Closure { captured, .. } => captured.iter().for_each(found),
            Body::Variable(value) => value.shared().into_iter().for_each(found),
        }
    }

    /// Moves everything that could be nested out.
    fn take_inside(&mut self, into: &mut Vec<Rc<Shared>>) {
        match mem::take(self) {
            Body::Nothing => {}
            Body::List(items) => into.extend(items.into_iter().filter_map(Value::into_shared)),
            Body::Table(table) => into.extend(
                table
                    .into_entries()
                    .flat_map(|(key, value)| [key, value])
                    .filter_map(Value::into_shared),
            ),
            Body::Closure { captured, .. } => into.extend(captured),
            Body::Variable(value) => into.extend(value.into_shared()),
        }
    }
}

impl Value {
    pub(crate) fn shared(&self) -> Option<&Rc<Shared>> {
        match self {
            Value::List(list) => Some(&list.0),
            Value::Object(object) => Some(&object.0),
            Value::Function(Function(
                Callable::Closure(shared)
                | Callable::Set(shared)
                | Callable::Map(shared)
                | Callable::Variable(shared),
            )) => Some(shared),
            _ => None,
        }
    }

    fn into_shared(self) -> Option<Rc<Shared>> {
        match self {
            Value::List(list) => Some(list.0),
            Value::Object(object) => Some(object.0),
            Value::Function(Function(
                Callable::Closure(shared)
                | Callable::Set(shared)
                | Callable::Map(shared)
                | Callable::Variable(shared),
            )) => Some(shared),
            _ => None,
        }
    }
}
