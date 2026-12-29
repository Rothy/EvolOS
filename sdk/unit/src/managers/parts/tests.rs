//! Two and more EvolOS with a part that follows the one with the note, and
//! others that want to do harm.

use super::super::*;
use crate::tests::{Home, Pc};

impl Pc {
    fn open(&mut self, to: PublicKey) -> &mut Line {
        let mut lines = self.managers.lines.iter_mut();
        let line = lines.find(|line| line.other() == Some(to));
        line.expect("a line that is open")
    }

    fn has_line(&self, to: PublicKey) -> bool {
        let mut lines = self.managers.lines.iter();
        lines.any(|line| line.other() == Some(to))
    }
}

impl Home {
    /// This one sends whatever it likes.
    fn send_bytes(&mut self, from: usize, to: usize, plain: &[u8]) {
        let key = self.key(to);
        let line = self.pcs[from].open(key);
        let State::Open(open) = &mut line.state else {
            unreachable!("it is open");
        };
        let (id, data) = (line.id, open.secured.encrypt(plain));
        self.send_raw(from, id, data);
    }

    fn send_raw(&mut self, from: usize, id: u32, data: Vec<u8>) {
        let send = UnitConnectionRequest::Send { id, data };
        self.carry(from, Vec::from([Act::Network(send)]));
        self.deliver();
    }

    fn are_connected(&self, one: usize, other: usize) -> bool {
        self.pcs[one].has_line(self.key(other)) && self.pcs[other].has_line(self.key(one))
    }
}

#[test]
fn an_unknown_message_is_skipped_and_a_changed_one_ends_the_line() {
    for (from, to) in [(0, 1), (1, 0)] {
        let mut home = Home::together(2);
        // Another kind of message, and one with more behind it.
        for plain in [&[99, 1, 2][..], &[2, 0]] {
            home.send_bytes(from, to, plain);
            assert!(home.are_connected(0, 1));
        }
        home.write(0, "bread");
        home.pass(4);
        assert_eq!(home.texts(), ["bread", "bread"]);
        let key = home.key(to);
        let id = home.pcs[from].open(key).id;
        home.send_raw(from, id, crate::talk::frame(&[7; 30]));
        assert!(!home.are_connected(0, 1));
    }
}
