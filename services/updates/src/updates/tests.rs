use super::*;
use alloc::vec;

pub(super) const START: Duration = Duration::from_secs(5);
const LIST_ADDRESS: &str = "https://github.com/Rothy/EvolOS/releases/latest/download/EVOLOS.LST";
const CLOCK_ADDRESS: &str = "https://github.com/Rothy/EvolOS/releases/download/v0.3.0/CLOCK.ELF";

pub(super) fn updates(mode: UpdateMode) -> Updates {
    let mut updates = Updates::default();
    updates.handle(Input::ChatConnected, START);
    updates.handle(Input::FetcherConnected, START);
    let running = RunningVersion {
        state: UpdateState::Unknown,
        failed: Some(7),
    };
    let outputs = order(&mut updates, UpdateOrder::Running(running));
    assert_eq!(outputs, [Output::Chat(UpdateState::Unknown)]);
    assert!(updates.request_now(UpdateRequest::Mode(mode)).is_empty());
    updates
}

impl Updates {
    fn request_now(&mut self, request: UpdateRequest) -> Vec<Output> {
        self.handle(Input::Chat(request), START)
    }
}

pub(super) fn order(updates: &mut Updates, order: UpdateOrder) -> Vec<Output> {
    updates.handle(Input::Manager(order), START)
}

pub(super) fn event(updates: &mut Updates, event: FetchEvent) -> Vec<Output> {
    updates.handle(Input::Fetcher(event), START)
}

pub(super) fn get(id: u32, address: &str) -> Output {
    let address = address.into();
    Output::Fetcher(FetchRequest::Get { id, address })
}

fn new_version(number: u32) -> UpdateOrder {
    UpdateOrder::Checked(Some(NewVersion {
        number,
        version: "0.3.0".into(),
        bytes: 100_000,
    }))
}

fn available() -> UpdateState {
    UpdateState::Available {
        version: "0.3.0".into(),
        bytes: 100_000,
    }
}

fn loading(done: u64, is_waiting: bool) -> Output {
    Output::Chat(UpdateState::Loading {
        version: "0.3.0".into(),
        done,
        bytes: 100_000,
        is_waiting,
    })
}

fn load_clock(updates: &mut Updates) -> Vec<Output> {
    let name = "CLOCK.ELF".into();
    let bytes = 100_000;
    order(updates, UpdateOrder::Load { name, bytes })
}

/// A person found a new version and wants it. The first file is on its way.
pub(super) fn at_the_first_file() -> Updates {
    let mut updates = updates(UpdateMode::Manual);
    updates.request_now(UpdateRequest::Check);
    event(&mut updates, FetchEvent::Done { id: 1 });
    let outputs = order(&mut updates, new_version(2));
    assert_eq!(outputs, [Output::Chat(available())]);
    let outputs = updates.request_now(UpdateRequest::Install);
    let install = Output::Manager(UpdateAnswer::Install);
    assert_eq!(outputs, [install, loading(0, false)]);
    assert_eq!(load_clock(&mut updates), [get(2, CLOCK_ADDRESS)]);
    event(
        &mut updates,
        FetchEvent::Found {
            id: 2,
            size: 100_000,
        },
    );
    updates
}

/// Sends so many bytes and returns what the last ones caused.
pub(super) fn data(updates: &mut Updates, id: u32, bytes: usize) -> Vec<Output> {
    let mut last = Vec::new();
    for part in vec![3; bytes].chunks(800) {
        assert!(!updates.is_full());
        let data = part.to_vec();
        last = event(updates, FetchEvent::Data { id, data });
    }
    last
}

#[test]
fn off_asks_nobody() {
    let mut updates = updates(UpdateMode::Off);
    assert!(updates.request_now(UpdateRequest::Check).is_empty());
    assert!(updates.request_now(UpdateRequest::Install).is_empty());
    assert_eq!(updates.deadline(), None);
    assert!(updates.handle(Input::Nothing, START + 9 * DAY).is_empty());
}

#[test]
fn nothing_happens_before_somebody_chose() {
    let mut updates = Updates::default();
    updates.handle(Input::FetcherConnected, START);
    assert!(updates.request_now(UpdateRequest::Check).is_empty());
    assert!(updates.handle(Input::Nothing, START + DAY).is_empty());
}

#[test]
fn manual_asks_only_when_told() {
    let mut updates = updates(UpdateMode::Manual);
    assert_eq!(updates.deadline(), None);
    assert!(updates.handle(Input::Nothing, START + 9 * DAY).is_empty());
    let outputs = updates.request_now(UpdateRequest::Check);
    let checking = Output::Chat(UpdateState::Checking);
    assert_eq!(outputs, [get(1, LIST_ADDRESS), checking]);
    // Asking twice changes nothing.
    assert!(updates.request_now(UpdateRequest::Check).is_empty());

    event(&mut updates, FetchEvent::Found { id: 1, size: 5 });
    let first = event(
        &mut updates,
        FetchEvent::Data {
            id: 1,
            data: vec![1; 3],
        },
    );
    let second = event(
        &mut updates,
        FetchEvent::Data {
            id: 1,
            data: vec![2; 2],
        },
    );
    let put = |start, data| [Output::Put { start, data }];
    assert_eq!(first, put(0, vec![1; 3]));
    assert_eq!(second, put(3, vec![2; 2]));
    let done = event(&mut updates, FetchEvent::Done { id: 1 });
    assert_eq!(done, [Output::Manager(UpdateAnswer::List { bytes: 5 })]);
    let outputs = order(&mut updates, UpdateOrder::Checked(None));
    assert_eq!(outputs, [Output::Chat(UpdateState::Newest)]);
}

#[test]
fn a_long_list_is_refused() {
    let mut updates = updates(UpdateMode::Manual);
    updates.request_now(UpdateRequest::Check);
    let size = MAX_LIST as u64 + 1;
    let outputs = event(&mut updates, FetchEvent::Found { id: 1, size });
    let failed = UpdateState::Failed(UpdateProblem::Signature);
    let stop = Output::Fetcher(FetchRequest::Stop);
    assert_eq!(outputs, [stop, Output::Chat(failed)]);
}

#[test]
fn a_project_without_a_version_has_nothing_new() {
    let mut updates = updates(UpdateMode::Manual);
    updates.request_now(UpdateRequest::Check);
    let problem = FetchProblem::Refused(404);
    let outputs = event(&mut updates, FetchEvent::Failed { id: 1, problem });
    assert_eq!(outputs, [Output::Chat(UpdateState::Newest)]);
}

#[test]
fn a_file_goes_to_the_manager_in_pieces() {
    let mut updates = at_the_first_file();
    let outputs = data(&mut updates, 2, PIECE + 64);
    let bytes = PIECE as u32;
    assert_eq!(outputs[1], Output::Manager(UpdateAnswer::Piece { bytes }));
    assert_eq!(outputs[2], loading(PIECE as u64, false));
    assert!(updates.is_full());

    // What did not fit comes first.
    let outputs = order(&mut updates, UpdateOrder::Next);
    let rest = PIECE.next_multiple_of(800) - PIECE;
    let data_left = vec![3; rest];
    assert_eq!(
        outputs,
        [Output::Put {
            start: 0,
            data: data_left
        }]
    );
    let outputs = data(&mut updates, 2, 100_000 - PIECE - rest);
    let bytes = 100_000 - PIECE as u32;
    assert_eq!(outputs[1], Output::Manager(UpdateAnswer::Piece { bytes }));

    let outputs = order(&mut updates, UpdateOrder::Stored { takes_over: false });
    let version = "0.3.0".into();
    assert_eq!(outputs, [Output::Chat(UpdateState::NextStart { version })]);
    // It waits for the start, so there is nothing to look for.
    assert!(updates.request_now(UpdateRequest::Check).is_empty());
}

#[test]
fn a_broken_connection_goes_on_where_it_was() {
    let mut updates = at_the_first_file();
    data(&mut updates, 2, 1600);
    let problem = FetchProblem::Broken;
    let outputs = event(&mut updates, FetchEvent::Failed { id: 2, problem });
    assert_eq!(outputs, [loading(0, true)]);
    let deadline = updates.deadline().unwrap();
    assert_eq!(deadline, START + PAUSE);
    let outputs = updates.handle(Input::Nothing, deadline);
    let rest = FetchRequest::GetRest {
        id: 3,
        address: CLOCK_ADDRESS.into(),
        start: 1600,
    };
    assert_eq!(outputs, [Output::Fetcher(rest)]);
    // Data of the old connection no longer counts.
    let old = FetchEvent::Data {
        id: 2,
        data: vec![9],
    };
    assert!(event(&mut updates, old).is_empty());
    let size = 100_000 - 1600;
    let outputs = event(&mut updates, FetchEvent::Found { id: 3, size });
    assert_eq!(outputs, [loading(0, false)]);
}

#[test]
fn a_fetcher_that_ends_while_the_manager_reads_loses_nothing() {
    let mut updates = at_the_first_file();
    data(&mut updates, 2, PIECE);
    assert!(updates.is_full());
    updates.handle(Input::FetcherLost, START);
    updates.handle(Input::FetcherConnected, START);
    let outputs = order(&mut updates, UpdateOrder::Next);
    let start = PIECE.next_multiple_of(800).min(PIECE) as u64;
    let is_rest = |output: &Output| matches!(output, Output::Fetcher(FetchRequest::GetRest { start: from, .. }) if *from == start);
    assert!(outputs.iter().any(is_rest), "{outputs:?}");
}

#[test]
fn it_gives_up_after_some_tries() {
    let mut updates = at_the_first_file();
    let mut now = START;
    for id in 2.. {
        let problem = FetchProblem::Offline;
        let failed = FetchEvent::Failed { id, problem };
        let outputs = updates.handle(Input::Fetcher(failed), now);
        let Some(deadline) = updates.deadline() else {
            assert!(outputs.contains(&Output::Manager(UpdateAnswer::Stop)));
            let failed = UpdateState::Failed(UpdateProblem::Offline);
            assert_eq!(outputs.last(), Some(&Output::Chat(failed)));
            assert_eq!(id, 1 + TRIES);
            return;
        };
        now = deadline;
        updates.handle(Input::Nothing, now);
    }
}

#[test]
fn a_file_with_another_size_ends_the_update() {
    let mut updates = at_the_first_file();
    let outputs = event(&mut updates, FetchEvent::Found { id: 2, size: 99 });
    let stop = Output::Manager(UpdateAnswer::Stop);
    assert!(outputs.contains(&stop));
    let failed = UpdateState::Failed(UpdateProblem::WrongFile);
    assert_eq!(outputs.last(), Some(&Output::Chat(failed)));
}

#[test]
fn a_person_can_stop_it() {
    for off in [UpdateRequest::Stop, UpdateRequest::Mode(UpdateMode::Off)] {
        let mut updates = at_the_first_file();
        let outputs = updates.request_now(off);
        let expected = [
            Output::Fetcher(FetchRequest::Stop),
            Output::Manager(UpdateAnswer::Stop),
            Output::Chat(UpdateState::Unknown),
        ];
        assert_eq!(outputs, expected);
        // An order that was on its way comes too late.
        assert!(load_clock(&mut updates).is_empty());
    }
}

#[test]
fn automatic_looks_once_a_day_and_installs() {
    let mut updates = updates(UpdateMode::Automatic);
    let first = START + FIRST_LOOK;
    assert_eq!(updates.deadline(), Some(first));
    let outputs = updates.handle(Input::Nothing, first);
    assert_eq!(outputs, [get(1, LIST_ADDRESS)]);
    updates.handle(Input::Fetcher(FetchEvent::Done { id: 1 }), first);
    let checked = UpdateOrder::Checked(None);
    updates.handle(Input::Manager(checked), first);
    assert_eq!(updates.deadline(), Some(first + DAY));

    let next = first + DAY;
    assert_eq!(updates.handle(Input::Nothing, next), [get(2, LIST_ADDRESS)]);
    updates.handle(Input::Fetcher(FetchEvent::Done { id: 2 }), next);
    let outputs = updates.handle(Input::Manager(new_version(8)), next);
    assert_eq!(outputs[0], Output::Manager(UpdateAnswer::Install));
}

#[test]
fn automatic_is_quiet_without_a_network() {
    let mut updates = updates(UpdateMode::Automatic);
    let first = START + FIRST_LOOK;
    updates.handle(Input::Nothing, first);
    let problem = FetchProblem::Offline;
    let failed = FetchEvent::Failed { id: 1, problem };
    assert!(updates.handle(Input::Fetcher(failed), first).is_empty());
    assert_eq!(updates.deadline(), Some(first + LOOK_AGAIN));
}

#[test]
fn automatic_does_not_take_a_version_that_did_not_work() {
    let mut updates = updates(UpdateMode::Automatic);
    let first = START + FIRST_LOOK;
    updates.handle(Input::Nothing, first);
    updates.handle(Input::Fetcher(FetchEvent::Done { id: 1 }), first);
    let outputs = updates.handle(Input::Manager(new_version(7)), first);
    assert!(outputs.is_empty());

    // But a person may try it again.
    let outputs = updates.request_now(UpdateRequest::Check);
    assert_eq!(outputs[0], get(2, LIST_ADDRESS));
}

#[test]
fn a_new_chat_hears_where_things_are() {
    let mut updates = at_the_first_file();
    let outputs = updates.handle(Input::ChatConnected, START);
    assert_eq!(outputs, [loading(0, false)]);
}

#[test]
fn a_version_that_takes_over_says_when_it_stays() {
    let mut updates = at_the_first_file();
    let version = String::from("0.3.0");
    let states = [
        (
            UpdateOrder::Stored { takes_over: true },
            UpdateState::TakesOver {
                version: version.clone(),
            },
        ),
        (
            UpdateOrder::Runs {
                version: version.clone(),
            },
            UpdateState::OnTrial { version },
        ),
        (UpdateOrder::Works, UpdateState::Newest),
    ];
    for (message, state) in states {
        assert_eq!(order(&mut updates, message), [Output::Chat(state)]);
    }
}

#[test]
fn only_a_build_for_a_test_pc_follows_a_channel() {
    assert_eq!(CHANNEL, None);
    assert_eq!(list_address(None), LIST_ADDRESS);
    assert_eq!(file_address(None, "0.3.0", "CLOCK.ELF"), CLOCK_ADDRESS);
    let channel = "https://github.com/Rothy/EvolOS/releases/download/test";
    assert_eq!(list_address(Some("test")), format!("{channel}/EVOLOS.LST"));
    let clock = file_address(Some("test"), "0.3.0-test.1", "CLOCK.ELF");
    assert_eq!(clock, format!("{channel}/CLOCK.ELF"));
}
