//! Which cell gets which end of a channel for a session with another computer, and in
//! which order: docs/adr/0073-operate-another-evolos.md

use evolos_cell::api::Error;
use evolos_protocol::{RemoteSide, Service, What};

/// The cells of this computer that a session needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Display,
    Network,
    Devices,
    /// The cell `remote`.
    Remote,
    /// The cell of the view with this number.
    View(usize),
}

pub trait Cells {
    /// One end. It closes when it goes out of scope.
    type Channel;

    fn channel(&mut self) -> Result<(Self::Channel, Self::Channel), Error>;
    /// Closes the channel if that cell does not run or does not take it.
    fn connect(
        &mut self,
        cell: Part,
        service: Service,
        channel: Self::Channel,
    ) -> Result<(), Error>;
    /// The cell `remote`, which has to be gone before.
    fn start_remote(&mut self) -> Result<(), Error>;
    /// Does nothing if it does not run.
    fn end_remote(&mut self);
    fn is_remote_running(&self) -> bool;
    /// `devices` hears that a person here stopped the session.
    fn tell_stopped(&mut self);
}

/// Starts `remote` anew. `devices` gets its channel in any case: if something else does
/// not work, that one closes, and `devices` notices it. The display lets nobody use this
/// computer who came without [`Service::Operate`].
pub fn open(cells: &mut impl Cells, what: What) -> Result<(), Error> {
    cells.end_remote();
    let (own, other) = cells.channel()?;
    let session = Service::Session(RemoteSide::Shown);
    cells.connect(Part::Devices, session, other)?;
    let opened = start(cells, own, what);
    if opened.is_err() {
        cells.end_remote();
    }
    opened
}

fn start<C: Cells>(cells: &mut C, session: C::Channel, what: What) -> Result<(), Error> {
    let side = RemoteSide::Shown;
    cells.start_remote()?;
    cells.connect(Part::Remote, Service::Session(side), session)?;
    introduce(
        cells,
        Part::Remote,
        Part::Network,
        Service::PassedLine(side),
    )?;
    // Last, because the sign on the screen comes with it.
    let screen = match what {
        What::See => Service::Show,
        What::Operate => Service::Operate,
    };
    introduce(cells, Part::Remote, Part::Display, screen)
}

/// Both ends have to arrive. A cell whose channel is closed from the beginning would
/// take that for the end of a session.
fn introduce(
    cells: &mut impl Cells,
    one: Part,
    other: Part,
    service: Service,
) -> Result<(), Error> {
    let (first, second) = cells.channel()?;
    cells.connect(one, service, first)?;
    cells.connect(other, service, second)
}

/// `devices` hears it first. The other way round, it could take the end of the cell for
/// a fault. Without a session, there is nothing to hear.
pub fn stop(cells: &mut impl Cells) {
    if cells.is_remote_running() {
        cells.tell_stopped();
        cells.end_remote();
    }
}

/// A view that shows another computer. After an error, it has to end.
pub fn look(cells: &mut impl Cells, view: usize) -> Result<(), Error> {
    let (view, side) = (Part::View(view), RemoteSide::Looker);
    introduce(cells, view, Part::Devices, Service::Session(side))?;
    introduce(cells, view, Part::Network, Service::PassedLine(side))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::RefCell,
        collections::{BTreeMap, BTreeSet},
        rc::Rc,
    };

    const SHOWN: RemoteSide = RemoteSide::Shown;
    const LOOKER: RemoteSide = RemoteSide::Looker;

    /// Knows its number and tells when it closes.
    struct End {
        number: usize,
        closed: Rc<RefCell<BTreeSet<usize>>>,
    }

    impl Drop for End {
        fn drop(&mut self) {
            self.closed.borrow_mut().insert(self.number);
        }
    }

    #[derive(Default)]
    struct Fake {
        /// What happened, one word for each step.
        steps: Vec<String>,
        ends: usize,
        closed: Rc<RefCell<BTreeSet<usize>>>,
        /// Who has which end.
        given: Vec<(Part, Service, End)>,
        is_running: bool,
        /// The step with this number does not work.
        fails_at: Option<usize>,
        attempts: usize,
    }

    impl Fake {
        fn attempt(&mut self) -> Result<(), Error> {
            self.attempts += 1;
            match self.fails_at == Some(self.attempts) {
                true => Err(Error::Limit),
                false => Ok(()),
            }
        }

        fn end_of(&self, part: Part, service: Service) -> Option<usize> {
            let mut given = self.given.iter().rev();
            let found = given.find(|(to, about, _)| (*to, *about) == (part, service));
            found.map(|(_, _, end)| end.number)
        }

        /// Both ends of one channel have a number: 2 and 3, 4 and 5, and so on.
        fn are_connected(&self, one: Part, other: Part, service: Service) -> bool {
            let (one, other) = (self.end_of(one, service), self.end_of(other, service));
            one.is_some() && one.map(|end| end ^ 1) == other
        }

        fn is_closed_for(&self, part: Part, service: Service) -> bool {
            let end = self.end_of(part, service).unwrap();
            self.closed.borrow().contains(&(end ^ 1))
        }
    }

    impl Cells for Fake {
        type Channel = End;

        fn channel(&mut self) -> Result<(End, End), Error> {
            self.attempt()?;
            self.ends += 2;
            let end = |number| End {
                number,
                closed: self.closed.clone(),
            };
            Ok((end(self.ends), end(self.ends + 1)))
        }

        fn connect(&mut self, cell: Part, service: Service, channel: End) -> Result<(), Error> {
            assert!(cell != Part::Remote || self.is_running);
            self.attempt()?;
            self.steps.push(format!("{cell:?} gets {service:?}"));
            self.given.push((cell, service, channel));
            Ok(())
        }

        fn start_remote(&mut self) -> Result<(), Error> {
            assert!(!self.is_running, "the last one is still there");
            // It can fail after the cell is there.
            self.is_running = true;
            self.steps.push("start".into());
            self.attempt()
        }

        fn end_remote(&mut self) {
            if core::mem::take(&mut self.is_running) {
                self.steps.push("end".into());
                self.given.retain(|(part, ..)| *part != Part::Remote);
            }
        }

        fn is_remote_running(&self) -> bool {
            self.is_running
        }

        fn tell_stopped(&mut self) {
            self.steps.push("stopped".into());
        }
    }

    #[test]
    fn a_session_connects_remote_with_its_three_neighbours() {
        let mut cells = Fake::default();
        assert_eq!(open(&mut cells, What::See), Ok(()));
        assert!(cells.are_connected(Part::Remote, Part::Devices, Service::Session(SHOWN)));
        assert!(cells.are_connected(Part::Remote, Part::Network, Service::PassedLine(SHOWN)));
        assert!(cells.are_connected(Part::Remote, Part::Display, Service::Show));
        assert_eq!(cells.given.len(), 6, "and nothing else");
        assert_eq!(cells.steps.last().unwrap(), "Display gets Show");
        assert!(cells.closed.borrow().is_empty());
    }

    /// Only the last channel is another one, so the display knows what counts.
    #[test]
    fn whoever_operates_has_one_other_channel() {
        let mut cells = Fake::default();
        assert_eq!(open(&mut cells, What::Operate), Ok(()));
        assert!(cells.are_connected(Part::Remote, Part::Display, Service::Operate));
        assert_eq!(cells.end_of(Part::Display, Service::Show), None);
        assert!(cells.are_connected(Part::Remote, Part::Devices, Service::Session(SHOWN)));
        assert!(cells.are_connected(Part::Remote, Part::Network, Service::PassedLine(SHOWN)));
        assert_eq!(cells.given.len(), 6, "and nothing else");
        assert_eq!(cells.steps.last().unwrap(), "Display gets Operate");
    }

    /// Whatever does not work: no half session stays, and `devices` notices it.
    #[test]
    fn devices_notices_a_session_that_cannot_begin() {
        for what in [What::See, What::Operate] {
            let mut all = Fake::default();
            assert_eq!(open(&mut all, what), Ok(()));
            for step in 3..=all.attempts {
                let mut cells = Fake {
                    fails_at: Some(step),
                    ..Fake::default()
                };
                assert_eq!(open(&mut cells, what), Err(Error::Limit), "{step}");
                assert!(!cells.is_running, "{step}");
                let session = Service::Session(SHOWN);
                assert!(cells.is_closed_for(Part::Devices, session), "{step}");
            }
        }
    }

    #[test]
    fn a_new_session_ends_the_last_one_first() {
        let mut cells = Fake::default();
        assert_eq!(open(&mut cells, What::See), Ok(()));
        let first = cells.end_of(Part::Display, Service::Show).unwrap();
        cells.steps.clear();
        assert_eq!(open(&mut cells, What::See), Ok(()));
        assert_eq!(cells.steps[0], "end");
        assert!(cells.closed.borrow().contains(&(first ^ 1)));
        assert!(cells.are_connected(Part::Remote, Part::Display, Service::Show));
    }

    /// Nothing of the right to operate stays for whoever comes next.
    #[test]
    fn whoever_only_sees_after_somebody_operated_gets_no_more() {
        for [first, next] in [
            [What::Operate, What::See],
            [What::See, What::Operate],
            [What::Operate, What::Operate],
        ] {
            let service = |what| match what {
                What::See => Service::Show,
                What::Operate => Service::Operate,
            };
            let mut cells = Fake::default();
            assert_eq!(open(&mut cells, first), Ok(()));
            let old = cells.end_of(Part::Display, service(first)).unwrap();
            assert_eq!(open(&mut cells, next), Ok(()));
            assert!(cells.closed.borrow().contains(&(old ^ 1)), "{first:?}");
            assert!(cells.are_connected(Part::Remote, Part::Display, service(next)));
            let of_remote = |(part, ..): &&(Part, Service, End)| *part == Part::Remote;
            let ends: Vec<_> = cells.given.iter().filter(of_remote).collect();
            assert_eq!(ends.len(), 3, "{first:?} and then {next:?}");
        }
    }

    #[test]
    fn a_stop_is_told_before_the_cell_ends_and_only_once() {
        let mut cells = Fake::default();
        stop(&mut cells);
        assert!(cells.steps.is_empty(), "there was nothing to stop");
        assert_eq!(open(&mut cells, What::See), Ok(()));
        cells.steps.clear();
        stop(&mut cells);
        stop(&mut cells);
        assert_eq!(cells.steps, ["stopped", "end"]);
        // Always means always: the next one can come at once.
        assert_eq!(open(&mut cells, What::See), Ok(()));
        assert!(cells.is_running);
    }

    #[test]
    fn a_view_looks_while_this_screen_is_shown_as_well() {
        let mut cells = Fake::default();
        assert_eq!(open(&mut cells, What::See), Ok(()));
        cells.steps.clear();
        assert_eq!(look(&mut cells, 7), Ok(()));
        let view = Part::View(7);
        assert!(cells.are_connected(view, Part::Devices, Service::Session(LOOKER)));
        assert!(cells.are_connected(view, Part::Network, Service::PassedLine(LOOKER)));
        assert_eq!(cells.steps.len(), 4, "it gets nothing else");
        assert!(cells.are_connected(Part::Remote, Part::Devices, Service::Session(SHOWN)));
        assert!(cells.is_running && cells.closed.borrow().is_empty());

        let steps = BTreeMap::from([(1, 0), (2, 0), (3, 1), (4, 2), (5, 2), (6, 3)]);
        for (step, given) in steps {
            let mut cells = Fake {
                fails_at: Some(step),
                ..Fake::default()
            };
            assert_eq!(look(&mut cells, 7), Err(Error::Limit));
            assert_eq!(cells.given.len(), given, "{step}");
        }
    }
}
