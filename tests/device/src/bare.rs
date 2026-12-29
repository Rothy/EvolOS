//! A new board at a cable that carries only bytes. Nobody can see there when the
//! wires start the chip again, so this guesses it from what arrives next.

use evolos_recognize::{MEMORY, Todo, fake::Board};

/// How each message to the program from the factory begins, and the first one.
const MARK: u8 = 0xC0;
const FIRST: [u8; 3] = [MARK, 0, 8];
/// Where the program that starts first is, and where the firmware is.
const PROGRAM: u8 = 0xE9;
const FIRMWARE: usize = 0x1_0000;

pub struct BareBoard(Board);

impl Default for BareBoard {
    /// An empty ESP32-C3.
    fn default() -> BareBoard {
        let mut board = Board::new(Some(5));
        // What its memory answers if it has 4 MB.
        board.registers.insert(0x6000_2058, 0x0016_0000);
        board.memory = vec![0xFF; MEMORY as usize];
        board.may_write = true;
        BareBoard(board)
    }
}

impl BareBoard {
    /// Bytes from the cable. `None` as soon as this firmware runs on it, and
    /// then they are for that.
    pub fn arrived(&mut self, bytes: &[u8], firmware: &[u8]) -> Option<Vec<u8>> {
        let board = &mut self.0;
        if bytes.starts_with(&FIRST) {
            board.waits = true;
        } else if board.packet.is_empty() && !bytes.starts_with(&[MARK]) {
            // Only a chip that has started again gets something else.
            board.waits = false;
            let is_there = board.memory[FIRMWARE..].starts_with(firmware);
            if board.memory[0] == PROGRAM && is_there {
                return None;
            }
        }
        if !board.waits {
            return Some(Vec::new());
        }
        let answer = board.do_it(Todo::Send(bytes.into()));
        // The other end has changed its speed too.
        board.speeds.1 = board.speeds.0;
        Some(answer)
    }
}
