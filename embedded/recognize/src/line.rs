//! The two ends of a port: what a look wants, and what arrives.

use alloc::{collections::VecDeque, vec::Vec};
use core::{
    cell::{Cell, RefCell},
    future::poll_fn,
    task::Poll,
    time::Duration,
};

/// What to do with the port, in this order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Todo {
    Send(Vec<u8>),
    /// Sets the two extra wires of the port. Boards restart the chip with them.
    Lines {
        dtr: bool,
        rts: bool,
    },
    /// Changes the speed of the port, in bits a second. A [`crate::Look`] never
    /// wants it.
    Speed(u32),
}

#[derive(Default)]
pub(crate) struct Line {
    pub now: Cell<Duration>,
    pub input: RefCell<VecDeque<u8>>,
    pub todo: RefCell<Vec<Todo>>,
}

/// More than any answer. A device that talks without end must not fill the memory.
const MOST: usize = 8 << 10;

impl Line {
    pub fn arrived(&self, data: &[u8]) {
        let mut input = self.input.borrow_mut();
        let free = MOST - input.len();
        input.extend(&data[..data.len().min(free)]);
    }

    pub fn send(&self, data: Vec<u8>) {
        self.todo.borrow_mut().push(Todo::Send(data));
    }

    pub fn lines(&self, dtr: bool, rts: bool) {
        self.todo.borrow_mut().push(Todo::Lines { dtr, rts });
    }

    pub fn speed(&self, speed: u32) {
        self.todo.borrow_mut().push(Todo::Speed(speed));
    }

    pub fn forget(&self) {
        self.input.borrow_mut().clear();
    }

    pub async fn sleep(&self, time: Duration) {
        let end = self.now.get() + time;
        poll_fn(|_| match self.now.get() >= end {
            true => Poll::Ready(()),
            false => Poll::Pending,
        })
        .await;
    }

    /// `None` if nothing came until then.
    pub async fn byte(&self, end: Duration) -> Option<u8> {
        poll_fn(|_| match self.input.borrow_mut().pop_front() {
            Some(byte) => Poll::Ready(Some(byte)),
            None if self.now.get() >= end => Poll::Ready(None),
            None => Poll::Pending,
        })
        .await
    }
}
