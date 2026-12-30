//! Whoever wants something to be kept hears what became of each one, in their order. A
//! yes only comes once the stick has it, or something newer:
//! docs/adr/0056-automation-beside-devices.md

use alloc::collections::VecDeque;
use evolos_protocol::NotKept;

/// Those that differ. More of them only come from somebody who wants to do harm, or if
/// the storage says nothing for minutes.
const MOST: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// The keeper has it, or something newer.
    Waiting,
    /// It was handed on with this number, which only grows.
    HandedOn(u32),
    Done(Result<(), NotKept>),
}

/// The open ones, without what is in them. Many of the same kind take no more room than
/// one.
#[derive(Default)]
pub struct Answers {
    open: VecDeque<(Step, u32)>,
}

impl Answers {
    fn add(&mut self, step: Step, count: u32) {
        match self.open.back_mut() {
            Some((last, all)) if *last == step => *all = all.saturating_add(count),
            _ => self.open.push_back((step, count)),
        }
        if self.open.len() > MOST {
            // Each one still gets its answer, and none a wrong yes.
            let counts = self.open.drain(..).map(|(_, count)| count);
            let all = counts.fold(0, u32::saturating_add);
            self.open.push_back((Step::Done(Err(NotKept::Busy)), all));
        }
    }

    /// The next one waits until the keeper hands it on.
    pub fn wait(&mut self) {
        self.add(Step::Waiting, 1);
    }

    /// The next one is the same as what was handed on with this number.
    pub fn known(&mut self, number: u32) {
        self.add(Step::HandedOn(number), 1);
    }

    pub fn refuse(&mut self, problem: NotKept) {
        self.add(Step::Done(Err(problem)), 1);
    }

    fn change(&mut self, new: impl Fn(Step) -> Step) {
        for (step, count) in core::mem::take(&mut self.open) {
            self.add(new(step), count);
        }
    }

    /// The keeper has handed on the newest one, which counts for all that waited.
    pub fn hand_on(&mut self, number: u32) {
        self.change(|step| match step {
            Step::Waiting => Step::HandedOn(number),
            step => step,
        });
    }

    /// What became of all that were handed on with this number or an earlier one.
    pub fn done(&mut self, up_to: u32, result: Result<(), NotKept>) {
        self.change(|step| match step {
            Step::HandedOn(number) if number <= up_to => Step::Done(result),
            step => step,
        });
    }

    /// Nobody will know any more what becomes of those without an answer.
    pub fn end(&mut self, problem: NotKept) {
        self.change(|step| match step {
            Step::Waiting | Step::HandedOn(_) => Step::Done(Err(problem)),
            step => step,
        });
    }

    /// The oldest and the newest number that wait for a word.
    fn handed_on(&self) -> impl DoubleEndedIterator<Item = u32> {
        self.open.iter().filter_map(|(step, _)| match step {
            Step::HandedOn(number) => Some(*number),
            Step::Waiting | Step::Done(_) => None,
        })
    }

    pub fn oldest(&self) -> Option<u32> {
        self.handed_on().next()
    }

    pub fn newest(&self) -> Option<u32> {
        self.handed_on().next_back()
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.open.front(), Some((Step::Done(_), _)))
    }

    /// The next answers that are the same, and how many.
    pub fn next_all(&mut self) -> Option<(u32, Result<(), NotKept>)> {
        let &(Step::Done(result), count) = self.open.front()? else {
            return None;
        };
        self.open.pop_front();
        Some((count, result))
    }

    pub fn next(&mut self) -> Option<Result<(), NotKept>> {
        let (count, result) = self.next_all()?;
        if count > 1 {
            self.open.push_front((Step::Done(result), count - 1));
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    const STICK: Result<(), NotKept> = Err(NotKept::Stick);
    const BUSY: Result<(), NotKept> = Err(NotKept::Busy);

    fn all(answers: &mut Answers) -> Vec<Result<(), NotKept>> {
        core::iter::from_fn(|| answers.next()).collect()
    }

    #[test]
    fn several_before_one_write_each_get_an_answer() {
        let mut answers = Answers::default();
        answers.wait();
        answers.wait();
        assert_eq!((all(&mut answers), answers.newest()), (vec![], None));
        answers.hand_on(5);
        answers.wait();
        answers.done(4, Ok(()));
        assert_eq!(all(&mut answers), [], "that was an older one");
        answers.done(5, Ok(()));
        assert_eq!(all(&mut answers), [Ok(()); 2], "the third one is not there");
        answers.hand_on(6);
        assert_eq!((answers.oldest(), answers.newest()), (Some(6), Some(6)));
        answers.done(9, Ok(()));
        assert_eq!(all(&mut answers), [Ok(())]);
    }

    #[test]
    fn they_stay_in_their_order() {
        let mut answers = Answers::default();
        answers.wait();
        answers.refuse(NotKept::Unfit);
        answers.hand_on(1);
        answers.wait();
        answers.hand_on(2);
        assert_eq!(all(&mut answers), [], "the first one is still open");
        assert_eq!((answers.oldest(), answers.newest()), (Some(1), Some(2)));
        answers.done(1, STICK);
        assert_eq!(all(&mut answers), [STICK, Err(NotKept::Unfit)]);
        answers.known(2);
        answers.wait();
        answers.end(NotKept::Unreachable);
        assert_eq!(all(&mut answers), [Err(NotKept::Unreachable); 3]);
        // A yes that comes after that belongs to nobody.
        answers.done(u32::MAX, Ok(()));
        assert_eq!(all(&mut answers), []);
    }

    #[test]
    fn a_flood_takes_no_memory_and_gets_no_wrong_yes() {
        let mut answers = Answers::default();
        for _ in 0..100_000 {
            answers.wait();
        }
        assert_eq!(answers.open.len(), 1);
        for number in 0..1000 {
            answers.hand_on(number);
            answers.wait();
            answers.refuse(NotKept::Unfit);
            assert!(answers.open.len() <= MOST);
        }
        answers.end(NotKept::Unreachable);
        let answers = all(&mut answers);
        assert_eq!(answers.len(), 102_000, "each one has an answer");
        assert!(!answers.contains(&Ok(())) && answers[0] == BUSY);
    }
}
