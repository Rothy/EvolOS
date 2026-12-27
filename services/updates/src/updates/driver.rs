//! Loads the signed list of drivers and single drivers from it. A person asks
//! for that, so it also works while EvolOS does not look for new versions.

use alloc::{format, string::String};
use evolos_protocol::{DriverProblem, FetchEvent, FetchProblem, FetchRequest, PIECE, UpdateAnswer};
use evolos_release::{DRIVERS_FILE, MAX_LIST, MAX_PROGRAM};

use super::{Job, Output, RELEASES, Updates};

/// One release for all of them, which is never the latest version of EvolOS.
const TAG: &str = "drivers";

const _: () = assert!(MAX_LIST <= PIECE && MAX_PROGRAM as usize <= PIECE);

pub enum Wanted {
    List,
    Program { file: String, bytes: u32 },
}

pub struct Load {
    wanted: Wanted,
    /// `None` while the manager reads the memory.
    id: Option<u32>,
    done: usize,
}

impl Load {
    fn has_room(&self, bytes: usize) -> bool {
        match self.wanted {
            Wanted::List => self.done + bytes <= MAX_LIST,
            Wanted::Program { bytes: all, .. } => self.done + bytes <= all as usize,
        }
    }

    fn can_have(&self, size: u64) -> bool {
        match self.wanted {
            Wanted::List => size <= MAX_LIST as u64,
            Wanted::Program { bytes, .. } => size == u64::from(bytes),
        }
    }

    fn is_wrong(&self) -> DriverProblem {
        match self.wanted {
            Wanted::List => DriverProblem::Signature,
            Wanted::Program { .. } => DriverProblem::WrongFile,
        }
    }
}

impl Updates {
    pub(super) fn want_driver(&mut self, wanted: Wanted) {
        self.wanted = Some(wanted);
    }

    /// Looking for a version takes a moment, loading one can take long.
    pub(super) fn begin_with_driver(&mut self) {
        match self.job {
            None => {
                if let Some(wanted) = self.wanted.take() {
                    self.load_for_driver(wanted);
                }
            }
            Some(Job::Install | Job::File(_)) => {
                if self.wanted.take().is_some() {
                    self.driver_answer(Err(DriverProblem::Busy));
                }
            }
            Some(Job::List { .. } | Job::Check | Job::Driver(_)) => {}
        }
    }

    fn load_for_driver(&mut self, wanted: Wanted) {
        if !self.has_fetcher {
            return self.driver_answer(Err(DriverProblem::Unreachable));
        }
        let file = match &wanted {
            Wanted::List => DRIVERS_FILE,
            Wanted::Program { file, .. } => file,
        };
        let address = format!("{RELEASES}/download/{TAG}/{file}");
        let id = self.next_id();
        self.job = Some(Job::Driver(Load {
            wanted,
            id: Some(id),
            done: 0,
        }));
        self.ask(FetchRequest::Get { id, address });
    }

    pub(super) fn driver_taken(&mut self) {
        self.job
            .take_if(|job| matches!(job, Job::Driver(Load { id: None, .. })));
    }

    pub(super) fn driver_fetched(&mut self, event: FetchEvent) {
        let Some(Job::Driver(load)) = &mut self.job else {
            return;
        };
        let (FetchEvent::Found { id: from, .. }
        | FetchEvent::Data { id: from, .. }
        | FetchEvent::Done { id: from }
        | FetchEvent::Failed { id: from, .. }) = event;
        if load.id != Some(from) {
            return;
        }
        match event {
            FetchEvent::Found { size, .. } if load.can_have(size) => {}
            FetchEvent::Data { data, .. } if load.has_room(data.len()) => {
                let start = load.done;
                load.done += data.len();
                self.outputs.push(Output::Put { start, data });
            }
            FetchEvent::Done { .. } => {
                load.id = None;
                let bytes = load.done as u32;
                self.driver_answer(Ok(bytes));
            }
            FetchEvent::Failed { problem, .. } => self.driver_not_fetched(problem),
            FetchEvent::Found { .. } | FetchEvent::Data { .. } => {
                let problem = load.is_wrong();
                self.job = None;
                self.ask(FetchRequest::Stop);
                self.driver_answer(Err(problem));
            }
        }
    }

    /// Nobody tries again, because a person waits and can decide that.
    pub(super) fn driver_not_fetched(&mut self, problem: FetchProblem) {
        let Some(Job::Driver(load)) = &self.job else {
            return;
        };
        if load.id.is_none() {
            return;
        }
        let problem = match problem {
            FetchProblem::Offline => DriverProblem::Offline,
            FetchProblem::Date => DriverProblem::Clock,
            FetchProblem::Refused(404) if matches!(load.wanted, Wanted::List) => {
                DriverProblem::NoList
            }
            _ => DriverProblem::Unreachable,
        };
        self.job = None;
        self.driver_answer(Err(problem));
    }

    fn driver_answer(&mut self, result: Result<u32, DriverProblem>) {
        let answer = UpdateAnswer::Fetched(result);
        self.outputs.push(Output::Manager(answer));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{START, at_the_first_file, data, event, get, order, updates};
    use super::super::{Input, UpdateOrder, UpdateProblem, UpdateRequest, UpdateState};
    use super::*;
    use alloc::vec::Vec;
    use evolos_protocol::UpdateMode;

    const LIST: &str = "https://github.com/Rothy/EvolOS/releases/download/drivers/DRIVERS.LST";
    const READER: &str = "https://github.com/Rothy/EvolOS/releases/download/drivers/reader-2.js";

    fn answer(result: Result<u32, DriverProblem>) -> Output {
        Output::Manager(UpdateAnswer::Fetched(result))
    }

    fn program(bytes: u32) -> UpdateOrder {
        let file = "reader-2.js".into();
        UpdateOrder::Driver { file, bytes }
    }

    fn failed(id: u32, problem: FetchProblem) -> FetchEvent {
        FetchEvent::Failed { id, problem }
    }

    fn done(updates: &mut Updates, id: u32) -> Vec<Output> {
        event(updates, FetchEvent::Done { id })
    }

    #[test]
    fn a_person_gets_drivers_also_without_updates() {
        for mode in [UpdateMode::Off, UpdateMode::Manual, UpdateMode::Automatic] {
            let mut updates = updates(mode);
            assert_eq!(order(&mut updates, UpdateOrder::Drivers), [get(1, LIST)]);
            assert_eq!(
                event(&mut updates, FetchEvent::Found { id: 1, size: 900 }),
                []
            );
            data(&mut updates, 1, 900);
            assert_eq!(done(&mut updates, 1), [answer(Ok(900))]);
            // The memory still belongs to the manager.
            assert_eq!(order(&mut updates, program(4)), []);
            let outputs = order(&mut updates, UpdateOrder::DriverTaken);
            assert_eq!(outputs, [get(2, READER)]);
            data(&mut updates, 2, 4);
            assert_eq!(done(&mut updates, 2), [answer(Ok(4))]);
        }
    }

    #[test]
    fn it_ends_with_the_reason() {
        for (problem, list, single) in [
            (
                FetchProblem::Offline,
                DriverProblem::Offline,
                DriverProblem::Offline,
            ),
            (
                FetchProblem::Date,
                DriverProblem::Clock,
                DriverProblem::Clock,
            ),
            (
                FetchProblem::Refused(404),
                DriverProblem::NoList,
                DriverProblem::Unreachable,
            ),
            (
                FetchProblem::Broken,
                DriverProblem::Unreachable,
                DriverProblem::Unreachable,
            ),
        ] {
            let mut updates = updates(UpdateMode::Off);
            order(&mut updates, UpdateOrder::Drivers);
            let outputs = event(&mut updates, failed(1, problem));
            assert_eq!(outputs, [answer(Err(list))]);
            order(&mut updates, program(4));
            let outputs = event(&mut updates, failed(2, problem));
            assert_eq!(outputs, [answer(Err(single))]);
        }
    }

    #[test]
    fn too_much_is_refused_at_once() {
        let stop = || Output::Fetcher(FetchRequest::Stop);
        let mut updates = updates(UpdateMode::Off);
        for (id, size) in [(1, 5), (2, 3)] {
            order(&mut updates, program(4));
            let outputs = event(&mut updates, FetchEvent::Found { id, size });
            assert_eq!(outputs, [stop(), answer(Err(DriverProblem::WrongFile))]);
        }
        order(&mut updates, program(4));
        let outputs = data(&mut updates, 3, 5);
        assert_eq!(outputs, [stop(), answer(Err(DriverProblem::WrongFile))]);
        order(&mut updates, UpdateOrder::Drivers);
        let size = MAX_LIST as u64 + 1;
        let outputs = event(&mut updates, FetchEvent::Found { id: 4, size });
        assert_eq!(outputs, [stop(), answer(Err(DriverProblem::Signature))]);
    }

    #[test]
    fn a_missing_way_out_has_an_answer() {
        let mut updates = updates(UpdateMode::Off);
        order(&mut updates, UpdateOrder::Drivers);
        let lost = [answer(Err(DriverProblem::Unreachable))];
        assert_eq!(updates.handle(Input::FetcherLost, START), lost);
        assert_eq!(order(&mut updates, UpdateOrder::Drivers), lost);
    }

    #[test]
    fn it_waits_for_the_look_at_versions() {
        let mut updates = updates(UpdateMode::Manual);
        updates.handle(Input::Chat(UpdateRequest::Check), START);
        assert_eq!(order(&mut updates, UpdateOrder::Drivers), []);
        done(&mut updates, 1);
        let outputs = order(&mut updates, UpdateOrder::Checked(None));
        assert_eq!(outputs, [get(2, LIST), Output::Chat(UpdateState::Newest)]);
    }

    #[test]
    fn a_new_version_comes_first() {
        let mut updates = at_the_first_file();
        let outputs = order(&mut updates, UpdateOrder::Drivers);
        assert_eq!(outputs, [answer(Err(DriverProblem::Busy))]);
        assert!(matches!(updates.job, Some(Job::File(_))));
    }

    #[test]
    fn what_happens_to_versions_does_not_end_it() {
        let mut updates = updates(UpdateMode::Automatic);
        order(&mut updates, UpdateOrder::Drivers);
        updates.handle(Input::Chat(UpdateRequest::Stop), START);
        updates.handle(Input::Chat(UpdateRequest::Mode(UpdateMode::Off)), START);
        let version = "0.3.0".into();
        let problem = UpdateProblem::DidNotWork { version };
        order(&mut updates, UpdateOrder::Failed(problem));
        assert_eq!(done(&mut updates, 1), [answer(Ok(0))]);
    }
}
