//! What a program is turned into before it runs: short instructions that work
//! on a stack.

use alloc::{boxed::Box, rc::Rc};
use core::cell::Cell;

use crate::{
    built_in::Methods,
    syntax::{Binary, Unary},
    value::Value,
};

/// Each counts as one step. The comments show the end of the stack before and
/// after.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Constant(u32),
    Small(i32),
    Undefined,
    Null,
    Flag(bool),

    /// Variables of the function. If a closure uses one, the slot holds a
    /// [`crate::value::Callable::Variable`].
    Get(u32),
    Set(u32),
    /// Gives a variable that a closure uses a new place, without a value.
    Fresh(u32),
    /// The same with the value it has.
    Renew(u32),
    /// Variables of the functions around.
    GetOuter(u32),
    SetOuter(u32),
    GetGlobal(u32),
    /// For `typeof`: undefined if nobody knows the name.
    FindGlobal(u32),
    SetGlobal(u32),
    /// Where a program declares it.
    FirstGlobal(u32),
    /// Adds to a variable of the function.
    Count {
        up: bool,
        slot: u32,
    },

    Pop,
    /// a → a a
    Double,
    /// a b → a b a b
    DoubleTwo,
    Unary(Unary),
    Binary(Binary),
    /// Any value → a number
    Number,
    /// So many values → one text
    Join(u32),

    Jump(u32),
    JumpIf(u32),
    JumpUnless(u32),
    /// Compares two values and jumps if that is not true.
    JumpUnlessBinary {
        binary: Binary,
        to: u32,
    },
    /// These keep the value and jump, or drop it and go on.
    AndJump(u32),
    OrJump(u32),
    ElseJump(u32),
    /// Jumps if there is a value. Drops undefined otherwise.
    GivenJump(u32),
    /// Turns null into undefined and jumps, or keeps the value and goes on.
    ChainJump(u32),

    /// object → value
    Member(u32),
    /// object key → value
    Index,
    /// object value → value, or nothing
    SetMember {
        keep: bool,
        name: u32,
    },
    /// object key value → value, or nothing
    SetIndex {
        keep: bool,
    },
    /// object key → flag
    Delete,

    /// function arguments → value
    Call(u32),
    /// object arguments → value
    CallMember {
        count: u16,
        name: u32,
    },
    /// arguments → value. The function is a constant.
    CallBuiltIn {
        count: u16,
        function: u32,
    },
    /// function list → value
    CallList,
    /// object list → value
    CallMemberList(u32),

    /// So many values → a list
    List(u32),
    /// list value → list
    Push,
    /// list value → list
    PushAll,
    Object,
    /// object value → object
    Put(u32),
    /// object key value → object
    PutKey,
    /// object value → object
    PutAll,
    Closure(u32),

    Return,
    Throw,
    /// Throws what a `finally` interrupted.
    ThrowAgain,
    /// Jumps there with the error on the stack if something goes wrong.
    Try(u32),
    EndTry,

    /// Any value → something for [`Op::Next`], into two slots
    Each {
        names: bool,
        slot: u32,
    },
    /// Adds the next value, or jumps.
    Next {
        slot: u16,
        to: u32,
    },
    /// Something with values in it → a list
    Listed,
    /// list → list value
    Item(u32),
    /// list → a list of everything from there
    Rest(u32),
    /// object names → an object without these
    RestObject(u32),
    /// Refuses undefined and null.
    Something,
}

impl Op {
    /// Where it may jump to.
    pub fn target(&mut self) -> Option<&mut u32> {
        match self {
            Op::Jump(to)
            | Op::JumpIf(to)
            | Op::JumpUnless(to)
            | Op::JumpUnlessBinary { to, .. }
            | Op::AndJump(to)
            | Op::OrJump(to)
            | Op::ElseJump(to)
            | Op::GivenJump(to)
            | Op::ChainJump(to)
            | Op::Try(to)
            | Op::Next { to, .. } => Some(to),
            _ => None,
        }
    }
}

/// Where a closure finds a variable when it is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Capture {
    /// In a slot of the function around it.
    Slot(u32),
    /// Among the variables that this function got itself.
    Outer(u32),
}

#[derive(Debug)]
pub struct Code {
    pub name: Rc<str>,
    pub ops: Box<[Op]>,
    pub lines: Box<[u32]>,
    /// The words for what an instruction works on, for messages.
    pub about: Box<[(u32, Rc<str>)]>,
    pub parameters: u32,
    /// Whether the last parameter takes all other arguments.
    pub has_rest: bool,
    pub slots: u32,
    pub captures: Box<[Capture]>,
}

impl Code {
    pub fn about(&self, at: usize) -> Option<&str> {
        let found = self
            .about
            .binary_search_by_key(&(at as u32), |(place, _)| *place);
        found.ok().map(|index| &*self.about[index].1)
    }
}

/// Everything that was compiled out of one source text.
#[derive(Debug)]
pub struct Module {
    pub constants: Box<[Constant]>,
    /// The first one runs the lines outside of functions.
    pub codes: Box<[Code]>,
    pub globals: Box<[Global]>,
    /// The machine that `globals` lead to right now.
    pub machine: Cell<u64>,
    /// Whether messages should name the line that called instead.
    pub is_hidden: bool,
}

#[derive(Debug)]
pub struct Constant {
    pub value: Value,
    /// The methods with this name.
    pub methods: Option<Box<Methods>>,
}

/// A name that is not from this text, or from outside of the functions.
#[derive(Debug)]
pub struct Global {
    pub name: Rc<str>,
    pub place: Cell<u32>,
}

/// The place of a global that the machine does not know.
pub const UNKNOWN: u32 = u32::MAX;
