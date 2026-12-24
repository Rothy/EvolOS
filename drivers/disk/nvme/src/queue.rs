//! A queue of commands to the controller and one of its answers.

use crate::registers::DOORBELLS;
use core::sync::atomic::{Ordering, fence};
use evolos_cell::{DeviceMemory, Memory};

/// Both queues fit into one page each.
pub const MOST_ENTRIES: usize = 16;
pub const COMMAND: usize = 64;
pub const ANSWER: usize = 16;

pub struct Command {
    pub code: u8,
    /// 0 if the command is for no namespace.
    pub namespace: u32,
    /// Where one page for the data begins, or 0.
    pub data: u64,
    /// The words 10 to 12. All others stay 0.
    pub words: [u32; 3],
}

pub struct Answer {
    pub id: u16,
    /// Kind and code of the error, 0 if there is none.
    pub status: u16,
}

pub struct Queue<M> {
    number: usize,
    /// Bytes from one doorbell to the next.
    stride: usize,
    entries: usize,
    commands: M,
    answers: M,
    tail: usize,
    head: usize,
    /// How the controller marks a new answer. It changes with every round.
    phase: bool,
    last_id: u16,
}

impl<M: DeviceMemory> Queue<M> {
    /// The memory has to be zero.
    pub fn new(number: usize, stride: usize, entries: usize, commands: M, answers: M) -> Self {
        Queue {
            number,
            stride,
            entries,
            commands,
            answers,
            tail: 0,
            head: 0,
            phase: true,
            last_id: 0,
        }
    }

    pub fn commands(&self) -> u64 {
        self.commands.bus()
    }

    pub fn answers(&self) -> u64 {
        self.answers.bus()
    }

    /// Returns the id of its answer. Only one command may be under way.
    pub fn send(&mut self, registers: &impl Memory, command: &Command) -> u16 {
        // All bits set would be reserved.
        self.last_id = (self.last_id + 1) & 0x7FFF;
        let mut words = [0; COMMAND / 4];
        words[0] = u32::from(self.last_id) << 16 | u32::from(command.code);
        words[1] = command.namespace;
        words[6] = command.data as u32;
        words[7] = (command.data >> 32) as u32;
        words[10..13].copy_from_slice(&command.words);
        for (index, word) in words.into_iter().enumerate() {
            self.commands.write(self.tail * COMMAND + index * 4, word);
        }
        self.tail = (self.tail + 1) % self.entries;
        fence(Ordering::SeqCst);
        let doorbell = DOORBELLS + 2 * self.number * self.stride;
        registers.write(doorbell, self.tail as u32);
        self.last_id
    }

    pub fn receive(&mut self, registers: &impl Memory) -> Option<Answer> {
        let last: u32 = self.answers.read(self.head * ANSWER + 12);
        if (last >> 16 & 1 != 0) != self.phase {
            return None;
        }
        // Everything else may be read only after this mark.
        fence(Ordering::SeqCst);
        self.head = (self.head + 1) % self.entries;
        self.phase ^= self.head == 0;
        let doorbell = DOORBELLS + (2 * self.number + 1) * self.stride;
        registers.write(doorbell, self.head as u32);
        Some(Answer {
            id: last as u16,
            status: (last >> 17 & 0x7FF) as u16,
        })
    }
}
