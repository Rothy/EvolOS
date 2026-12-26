use std::{collections::VecDeque, time::Duration};

use crate::{
    tests::{BRIDGE, Board},
    *,
};

const MEMORY: usize = 1 << 20;

fn esp32_c3() -> Board {
    let mut board = Board::new(Some(5));
    board.registers.insert(0x6000_2058, 0x0014_0000);
    with_memory(board)
}

fn esp32() -> Board {
    let mut board = Board::new(None);
    board.registers = [
        (0x4000_1000, 0x00F0_1D83),
        (0x3FF4_2080, 0x0014_0000),
        // Measures 44 MHz where 40 are right.
        (0x3FF5_F06C, 704 << 7),
        (0x3FF5_A010, 160),
    ]
    .into();
    with_memory(board)
}

/// Two pieces have something, the others are empty.
fn with_memory(mut board: Board) -> Board {
    board.may_write = true;
    board.memory = vec![0xFF; MEMORY];
    for (index, byte) in board.memory[..2 * PIECE].iter_mut().enumerate() {
        *byte = (index * 7 + index / 251) as u8;
    }
    board
}

/// Goes through all orders and leaves. Returns the events and how long it took.
fn visit(board: &mut Board, adapter: Adapter, orders: Vec<Order>) -> (Vec<Event>, Duration) {
    let mut visit = Visit::new(Some(adapter));
    board.inside = adapter == Adapter::Espressif;
    let mut orders = VecDeque::from(orders);
    let mut arriving = Vec::new();
    let mut events = Vec::new();
    for step in 0..600_000 {
        let now = Duration::from_millis(step);
        let done = visit.next(now, &arriving);
        arriving.clear();
        for todo in done.todo {
            arriving.extend(board.do_it(todo));
        }
        let Some(event) = done.event else {
            continue;
        };
        let is_over = matches!(event, Event::Left | Event::Silent);
        events.push(event);
        if is_over {
            assert!(!board.waits, "it has to run again");
            assert_eq!(board.speeds.1, SPEED);
            return (events, now);
        }
        visit.order(orders.pop_front().unwrap_or(Order::Leave));
    }
    panic!("no end after ten minutes");
}

/// Without the arrival and the end.
fn results(board: &mut Board, adapter: Adapter, orders: Vec<Order>) -> Vec<Event> {
    let mut events = visit(board, adapter, orders).0;
    let details = match events.remove(0) {
        Event::Arrived(details) => details,
        other => panic!("{other:?}"),
    };
    assert!(details.is_open());
    assert_eq!(events.pop(), Some(Event::Left));
    events
}

fn read_all() -> Vec<Order> {
    let starts = (0..MEMORY).step_by(PIECE);
    starts.map(|start| Order::Read(start as u32)).collect()
}

fn write_all(data: &[u8]) -> Vec<Order> {
    let pieces = data.chunks(PIECE).enumerate();
    pieces
        .map(|(number, piece)| Order::Write((number * PIECE) as u32, piece.into()))
        .collect()
}

fn content(events: Vec<Event>) -> Vec<u8> {
    let pieces = events.into_iter().map(|event| match event {
        Event::Read(piece) => piece,
        other => panic!("{other:?}"),
    });
    pieces.collect::<Vec<_>>().concat()
}

#[test]
fn the_memory_is_saved_replaced_and_put_back() {
    for (mut board, adapter) in [(esp32_c3(), Adapter::Espressif), (esp32(), BRIDGE)] {
        let before = board.memory.clone();
        let saved = content(results(&mut board, adapter, read_all()));
        assert!(saved == before && board.memory == before);

        // The last piece is short, and what was behind it must not stay.
        let new = vec![0x3C; PIECE + 5000];
        let written = results(&mut board, adapter, write_all(&new));
        assert_eq!(written, [Event::Written, Event::Written]);
        assert!(board.memory.starts_with(&new));
        assert!(board.memory[new.len()..].iter().all(|&byte| byte == 0xFF));

        results(&mut board, adapter, write_all(&saved));
        assert!(board.memory == before);
    }
}

#[test]
fn what_is_right_already_is_not_written() {
    let mut board = esp32_c3();
    let mut data = board.memory.clone();
    data[PIECE] ^= 1;
    board.wrote.clear();
    results(&mut board, Adapter::Espressif, write_all(&data));
    let memory = 0..MEMORY as u32;
    let wrote = board.wrote.iter().filter(|at| memory.contains(at));
    assert!(wrote.clone().count() == PIECE / 0x400);
    assert!(wrote.min() == Some(&(PIECE as u32)));
    assert!(board.memory == data);
}

#[test]
fn damaged_and_lost_bytes_are_found_and_repaired() {
    for (damaged, lost) in [(1, 0), (0, 1), (2, 1)] {
        let mut board = esp32_c3();
        let before = board.memory.clone();
        // The way there has to work, so the trouble begins with the first order.
        let events = with_trouble(&mut board, vec![Order::Read(0)], damaged, lost);
        assert!(events == [Event::Read(before[..PIECE].into())]);
        let new = vec![0x3C; PIECE];
        let events = with_trouble(&mut board, write_all(&new), damaged, lost);
        assert_eq!(events, [Event::Written]);
        assert!(board.memory.starts_with(&new));
    }
}

#[test]
fn what_stays_wrong_is_never_called_right() {
    let mut board = esp32_c3();
    let all = usize::MAX;
    assert_eq!(
        with_trouble(&mut board, vec![Order::Read(0)], all, 0),
        [Event::Failed]
    );
    assert_eq!(
        with_trouble(&mut board, vec![Order::Write(0, vec![1; PIECE])], all, 0),
        [Event::Failed]
    );
    assert_eq!(
        with_trouble(&mut board, vec![Order::Read(0)], 0, all),
        [Event::Failed]
    );
}

fn with_trouble(board: &mut Board, orders: Vec<Order>, damaged: usize, lost: usize) -> Vec<Event> {
    let mut visit = Visit::new(Some(Adapter::Espressif));
    board.inside = true;
    let count = orders.len();
    let mut arriving = Vec::new();
    let mut events = Vec::new();
    for step in 0..600_000 {
        let done = visit.next(Duration::from_millis(step), &arriving);
        arriving.clear();
        for todo in done.todo {
            arriving.extend(board.do_it(todo));
        }
        match done.event {
            Some(Event::Arrived(_)) => {
                (board.damaged, board.lost) = (damaged, lost);
                orders.iter().for_each(|order| visit.order(order.clone()));
            }
            Some(event) => events.push(event),
            None => {}
        }
        if events.len() == count {
            (board.damaged, board.lost) = (0, 0);
            return events;
        }
    }
    panic!("no end after ten minutes");
}

#[test]
fn a_cable_that_is_too_bad_for_the_speed_still_works() {
    let mut board = esp32();
    // The chip then runs at another speed than the port.
    board.registers.insert(0x3FF5_F06C, 640 << 7);
    let before = board.memory.clone();
    assert!(content(results(&mut board, BRIDGE, read_all())) == before);
    assert!(board.starts > 2, "it had to begin again");
}

#[test]
fn a_locked_or_unknown_chip_is_left_alone() {
    let mut locked = esp32_c3();
    locked.flags = 1;
    let mut encrypted = esp32_c3();
    encrypted.encryption = 1;
    let mut other = esp32_c3();
    other.chip = Some(9);
    for mut board in [locked, encrypted, other] {
        board.may_write = false;
        let orders = vec![Order::Read(0), Order::Write(0, vec![0; PIECE])];
        let (events, _) = visit(&mut board, Adapter::Espressif, orders);
        assert!(matches!(&events[0], Event::Arrived(details) if !details.is_open()));
        assert_eq!(events[1..], [Event::Failed, Event::Failed, Event::Left]);
    }
}

#[test]
fn an_order_outside_of_the_memory_does_nothing() {
    let mut board = esp32_c3();
    let before = board.memory.clone();
    let orders = vec![
        Order::Read(MEMORY as u32),
        Order::Read(5),
        Order::Read(u32::MAX - 0xFFFF),
        Order::Write(MEMORY as u32, vec![0]),
        Order::Write(0x1000, vec![0]),
        Order::Write(0, vec![0; PIECE + 1]),
    ];
    let events = results(&mut board, Adapter::Espressif, orders);
    assert!(events.iter().all(|event| *event == Event::Failed));
    assert!(board.memory == before);
}

#[test]
fn a_silent_board_ends_the_visit() {
    let mut board = esp32();
    board.has_buttons_only = true;
    assert_eq!(visit(&mut board, BRIDGE, vec![]).0, [Event::Silent]);
}
