//! What a program calculates with.

use alloc::{string::String, vec::Vec};

/// Lists, objects and functions are shared, as in JavaScript: a clone is the
/// same list.
#[derive(Clone, Debug)]
pub enum Value {
    Undefined,
    Null,
    Flag(bool),
    Number(f64),
    Text(Text),
    List(List),
    Object(Object),
    /// Also `Set`, `Map` and the names of the language, which no JSON can hold.
    Function(Function),
}

#[derive(Clone, Debug)]
pub struct Text {}
#[derive(Clone, Debug)]
pub struct List {}
#[derive(Clone, Debug)]
pub struct Object {}
#[derive(Clone, Debug)]
pub struct Function {}

impl Value {
    pub fn new_text(_text: &str) -> Self {
        todo!()
    }

    pub fn new_list(_items: Vec<Value>) -> Self {
        todo!()
    }

    pub fn new_object(_entries: Vec<(String, Value)>) -> Self {
        todo!()
    }

    pub fn as_flag(&self) -> Option<bool> {
        todo!()
    }

    pub fn as_number(&self) -> Option<f64> {
        todo!()
    }

    pub fn as_text(&self) -> Option<&str> {
        todo!()
    }

    pub fn as_list(&self) -> Option<&List> {
        todo!()
    }

    pub fn as_object(&self) -> Option<&Object> {
        todo!()
    }

    /// Undefined or null.
    pub fn is_nothing(&self) -> bool {
        todo!()
    }

    /// Whether it counts as true in a condition.
    pub fn truthy(&self) -> bool {
        todo!()
    }

    /// `String(value)`
    pub fn text(&self) -> String {
        todo!()
    }

    /// `Number(value)`
    pub fn number(&self) -> f64 {
        todo!()
    }

    /// `===`
    pub fn same(&self, _other: &Value) -> bool {
        todo!()
    }

    /// Whether everything inside is equal, also in different lists.
    pub fn equal(&self, _other: &Value) -> bool {
        todo!()
    }
}

impl Text {
    pub fn as_str(&self) -> &str {
        todo!()
    }
}

impl List {
    pub fn len(&self) -> usize {
        todo!()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, _index: usize) -> Option<Value> {
        todo!()
    }

    pub fn items(&self) -> Vec<Value> {
        todo!()
    }
}

impl Object {
    pub fn get(&self, _name: &str) -> Option<Value> {
        todo!()
    }

    pub fn entries(&self) -> Vec<(String, Value)> {
        todo!()
    }
}
