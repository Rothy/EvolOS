//! EvolOS Embedded gets on a board that behaves like a real one, from a file on
//! the stick.

use std::{collections::VecDeque, time::Duration};

use evolos_fake_device::signed;
use evolos_protocol::{BoardProblem, BoardStep, SerialEvent, SerialRequest};
use evolos_recognize::{Adapter, MEMORY, PIECE, Todo, fake::Board, fresh};

use crate::{Done, FirmwareFile, Installing, Place};

const PORT: u32 = 3;
const CHIP: &str = "ESP32-C3";

struct Table {
    board: Board,
    installing: Installing,
    now: Duration,
    steps: Vec<BoardStep>,
    /// What the driver says next.
    waiting: VecDeque<SerialEvent>,
    is_open: bool,
    is_over: bool,
}

fn board() -> Board {
    let mut board = Board::new(Some(5));
    // The memory has 4 MB.
    board.registers.insert(0x6000_2058, 0x0016_0000);
    board.memory = vec![0x5A; MEMORY as usize];
    board.may_write = true;
    board.inside = true;
    board
}

fn place(runs: Option<&str>) -> Place {
    Place {
        port: PORT,
        adapter: Some(Adapter::Espressif),
        chip: CHIP.into(),
        runs: runs.map(String::from),
    }
}

fn content() -> Vec<u8> {
    (0..PIECE * 2 + 77).map(|byte| (byte / 3) as u8).collect()
}

/// As it is on the stick.
fn file(version: &str) -> Vec<u8> {
    signed(CHIP, version, 1, &content())
}

impl Table {
    fn new(board: Board, runs: Option<&str>) -> Table {
        let file = file("0.9.0");
        let begun = Installing::new(1, place(runs), Some(&file), Duration::ZERO);
        let Ok((installing, open)) = begun else {
            panic!("it has to begin");
        };
        let mut table = Table {
            board,
            installing,
            now: Duration::ZERO,
            steps: Vec::new(),
            waiting: VecDeque::new(),
            is_open: false,
            is_over: false,
        };
        table.done(Done {
            driver: vec![open],
            ..Done::default()
        });
        table
    }

    fn done(&mut self, done: Done) {
        self.steps.extend(done.chat);
        self.is_over |= done.is_over;
        for request in done.driver {
            match request {
                SerialRequest::Open { speed, .. } => {
                    self.is_open = true;
                    self.board.do_it(Todo::Speed(speed));
                    self.waiting.push_back(SerialEvent::Opened { port: PORT });
                }
                SerialRequest::Close { .. } => self.is_open = false,
                SerialRequest::Write { bytes, .. } => {
                    assert!(self.is_open);
                    for part in self.board.do_it(Todo::Send(bytes)).chunks(60) {
                        let (port, bytes) = (PORT, part.into());
                        self.waiting.push_back(SerialEvent::Data { port, bytes });
                    }
                }
                SerialRequest::SetLines { dtr, rts, .. } => {
                    self.board.do_it(Todo::Lines { dtr, rts });
                }
            }
        }
    }

    /// Until this is true, or nothing more happens.
    fn run(&mut self, until: impl Fn(&Table) -> bool) {
        for _ in 0..600_000 {
            if self.is_over || until(self) {
                return;
            }
            self.now += Duration::from_millis(1);
            let done = match self.waiting.pop_front() {
                Some(event) => self.installing.event(event, self.now),
                None => self.installing.time(self.now),
            };
            self.done(done);
        }
        panic!("no end after ten minutes");
    }

    fn end(&mut self) -> &BoardStep {
        self.run(|_| false);
        assert!(!self.is_open && !self.board.waits);
        self.steps.last().unwrap()
    }
}

fn failed(problem: BoardProblem) -> BoardStep {
    BoardStep::Failed(problem)
}

#[test]
fn a_new_board_gets_all_that_it_needs() {
    let mut table = Table::new(board(), None);
    assert_eq!(table.end(), &BoardStep::Done);
    for (start, mut piece) in fresh(CHIP, &content(), false).unwrap() {
        piece.resize(PIECE, 0xFF);
        assert!(
            table.board.memory[start as usize..].starts_with(&piece),
            "{start:#x}"
        );
    }
    // Nothing else is touched.
    assert!(
        table.board.memory[0x20_0000..0x3F_0000]
            .iter()
            .all(|&byte| byte == 0x5A)
    );
    let percent = [20, 40, 60, 80, 100].map(|percent| BoardStep::Writing { percent });
    assert_eq!(table.steps[..5], percent);
    assert_eq!(table.steps[5..], [BoardStep::Starting, BoardStep::Done]);
}

#[test]
fn a_device_with_an_older_version_keeps_what_it_knows() {
    let mut table = Table::new(board(), Some("0.8.0"));
    assert_eq!(table.end(), &BoardStep::Done);
    assert!(
        table.board.memory[0x3F_0000..]
            .iter()
            .all(|&byte| byte == 0x5A)
    );
}

#[test]
fn a_board_that_does_not_fit_stays_as_it_is() {
    let small = |board: &mut Board| {
        board.registers.insert(0x6000_2058, 0x0015_0000);
        board.memory.truncate(MEMORY as usize / 2);
    };
    let other = |board: &mut Board| board.chip = Some(9);
    let locked = |board: &mut Board| board.flags = 4;
    let encrypted = |board: &mut Board| board.encryption = 1;
    for change in [small, other, locked, encrypted] {
        let mut board = board();
        change(&mut board);
        let mut table = Table::new(board, None);
        assert_eq!(table.end(), &failed(BoardProblem::Unfit));
        assert!(table.board.memory.iter().all(|&byte| byte == 0x5A));
    }
}

#[test]
fn without_a_file_nothing_happens_to_the_board() {
    let new = |file: Option<&[u8]>, runs| {
        let result = Installing::new(1, place(runs), file, Duration::ZERO);
        result.map(|(_, open)| open)
    };
    assert_eq!(new(None, None), Err(BoardProblem::NoFile));
    assert_eq!(new(Some(b"something"), None), Err(BoardProblem::NoFile));
    for runs in ["0.9.0", "0.10.0", "1.0.0"] {
        let result = new(Some(&file("0.9.0")), Some(runs));
        assert_eq!(result, Err(BoardProblem::NotNewer), "{runs}");
    }
}

#[test]
fn the_cable_can_go_at_any_time() {
    let gone = SerialEvent::Gone { port: PORT };
    let mut table = Table::new(board(), None);
    table.run(|table| table.steps.len() > 2);
    let done = table.installing.event(gone.clone(), table.now);
    table.done(done);
    assert!(table.is_over);
    assert_eq!(table.steps.last(), Some(&failed(BoardProblem::Unplugged)));

    // What it had is no reason to stop at the next try.
    table.board.waits = false;
    let mut table = Table::new(table.board, None);
    table.run(|table| table.steps.last() == Some(&BoardStep::Starting));
    // Some boards go and come back while they start.
    let done = table.installing.event(gone, table.now);
    table.done(done);
    assert_eq!(table.end(), &BoardStep::Done);
}

#[test]
fn a_board_that_stops_to_answer_is_an_end_too() {
    let mut table = Table::new(board(), None);
    table.run(|table| table.steps.len() > 2);
    table.board.lost = usize::MAX;
    table.run(|_| false);
    assert!(table.is_over && !table.is_open);
    assert_eq!(table.steps.last(), Some(&failed(BoardProblem::Stopped)));

    let mut table = Table::new(board(), None);
    table.board.lost = usize::MAX;
    table.board.has_buttons_only = true;
    table.run(|_| false);
    assert!(table.is_over);
}

#[test]
fn only_a_whole_file_for_this_chip_is_used() {
    let read = |file: &[u8]| FirmwareFile::read(CHIP, file);
    let good = file("0.9.0");
    let version = "0.9.0".into();
    let content = content();
    assert_eq!(read(&good), Some(FirmwareFile { version, content }));
    for end in [0, 7, 100, good.len() - 1] {
        assert_eq!(read(&good[..end]), None, "{end}");
    }
    assert_eq!(read(&signed("ESP32", "0.9.0", 1, &self::content())), None);
    let mut damaged = good.clone();
    *damaged.last_mut().unwrap() ^= 1;
    assert_eq!(read(&damaged), None);
}
