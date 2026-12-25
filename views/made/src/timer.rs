//! Timers: how they start, pause and move through their phases.

use alloc::{format, string::String, vec, vec::Vec};
use evolos_views::description::{
    ButtonLook, Description, Element, Entry, Expression, Single, What,
};

use crate::{
    Id, Made,
    calculate::{Steps, refresh},
    find,
    single::{minutes, number},
    tree::{Node, Shown, Writer, button, count},
};

const RUN: u8 = 1;
const RESET: u8 = 2;
const LAP: u8 = 3;

const MOST_LAPS: usize = 99;
const LONGEST: f64 = 1e9;

type Phases = [(String, Expression)];

/// A timer of the view. Its time is in the value that belongs to it.
#[derive(Debug)]
pub struct Clock {
    element: u16,
    stands: Stands,
    phase: usize,
    /// How long the phase takes.
    length: f64,
    /// The value before the first start.
    began: f64,
    laps: Vec<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    /// Not started yet. It shows the length as it is calculated.
    Fresh,
    Running,
    Paused,
    Over,
}

/// The timers of a view.
pub fn clocks(content: &[Element]) -> Vec<Clock> {
    let elements = 0..count(content);
    let timers = elements.filter(|&element| timer(content, element).is_some());
    let clock = |element| Clock {
        element,
        stands: Stands::Fresh,
        phase: 0,
        length: 0.0,
        began: 0.0,
        laps: Vec::new(),
    };
    timers.map(clock).collect()
}

fn timer(content: &[Element], element: u16) -> Option<(&Entry, &Phases)> {
    match &find(content, element)?.element.what {
        What::Timer { field, phases, .. } => Some((field, phases)),
        _ => None,
    }
}

fn seconds(single: &Single) -> f64 {
    let seconds = number(single);
    if seconds.is_finite() {
        libm::round(seconds).clamp(0.0, LONGEST)
    } else {
        0.0
    }
}

impl Writer<'_> {
    pub fn timer(&self, field: &Entry, phases: &Phases, has_laps: bool, id: Id) -> Shown {
        let now = seconds(&self.evaluator.target(field.target));
        let clock = self
            .made
            .clocks
            .iter()
            .find(|one| one.element == id.element);
        let mut all = vec![Shown::Note(self.text(&field.label))];
        if phases.len() > 1
            && let Some((name, _)) = phases.get(clock.map_or(0, |clock| clock.phase))
        {
            all.push(Shown::Badge(name.clone()));
        }
        all.push(Shown::Big(minutes(now)));
        if !phases.is_empty() {
            let length = clock.map_or(0.0, |clock| clock.length).max(1.0);
            all.push(Shown::Progress((now / length).min(1.0) as f32));
        }
        let mut nodes: Vec<Node> = all.into_iter().map(|what| Node { id, what }).collect();
        let is_running = clock.is_some_and(|clock| clock.stands == Stands::Running);
        let run = if is_running { "Pause" } else { "Start" };
        nodes.push(button(id.part(RUN), run, ButtonLook::Main, None));
        nodes.push(button(id.part(RESET), "Reset", ButtonLook::Normal, None));
        if has_laps {
            nodes.push(button(id.part(LAP), "Lap", ButtonLook::Normal, None));
        }
        let laps = clock.map_or(&[][..], |clock| &clock.laps);
        self.take_room(128 * (nodes.len() + laps.len()));
        if !laps.is_empty() {
            let what = Shown::Facts(written(laps));
            nodes.push(Node { id, what });
        }
        Shown::Column(nodes)
    }
}

/// The laps, the last one first.
fn written(laps: &[f64]) -> Vec<(String, String)> {
    let lap = |(index, lap): (usize, &f64)| {
        let time = minutes(*lap);
        let before = index.checked_sub(1).and_then(|before| laps.get(before));
        let text = match before {
            Some(before) => format!("{time} (+{})", minutes((lap - before).abs())),
            None => time,
        };
        (format!("Lap {}", index + 1), text)
    };
    laps.iter().enumerate().map(lap).rev().collect()
}

impl Made {
    /// Timers that were not started show how long they are going to take.
    pub(crate) fn follow_lengths(&mut self, view: &Description, steps: &Steps) {
        refresh(view, &mut self.state, steps);
        for at in 0..self.clocks.len() {
            let clock = &self.clocks[at];
            let Some((field, phases)) = timer(&view.content, clock.element) else {
                continue;
            };
            if clock.stands != Stands::Fresh || phases.is_empty() {
                continue;
            }
            let (phase, length) = self.next_phase(phases, 0, steps).unwrap_or_default();
            let now = number(&self.evaluator(None, steps).target(field.target));
            if now != length {
                let new = Single::Number(length);
                self.state.set(view, field.target, None, new);
                refresh(view, &mut self.state, steps);
            }
            (self.clocks[at].phase, self.clocks[at].length) = (phase, length);
        }
    }

    /// The first phase that takes any time, beginning with this one.
    fn next_phase(&self, phases: &Phases, from: usize, steps: &Steps) -> Option<(usize, f64)> {
        let evaluator = self.evaluator(None, steps);
        let mut all = (0..phases.len()).map(|offset| {
            let phase = (from + offset) % phases.len();
            (phase, seconds(&evaluator.single(&phases[phase].1)))
        });
        all.find(|(_, length)| *length > 0.0)
    }

    pub(crate) fn press_timer(&mut self, view: &Description, id: Id, steps: &Steps) {
        let mut clocks = self.clocks.iter();
        let Some(at) = clocks.position(|clock| clock.element == id.element) else {
            return;
        };
        let Some((field, phases)) = timer(&view.content, id.element) else {
            return;
        };
        let now = seconds(&self.evaluator(None, steps).target(field.target));
        let clock = &mut self.clocks[at];
        match (id.part, clock.stands) {
            (RUN, Stands::Running) => clock.stands = Stands::Paused,
            (RUN, Stands::Paused) => clock.stands = Stands::Running,
            (RUN, Stands::Fresh) if phases.is_empty() || clock.length > 0.0 => {
                (clock.stands, clock.began) = (Stands::Running, now);
            }
            (RUN, Stands::Over) => {
                self.reset(view, at, field);
                self.follow_lengths(view, steps);
                if self.clocks[at].length > 0.0 {
                    self.clocks[at].stands = Stands::Running;
                }
            }
            (RESET, Stands::Running | Stands::Paused | Stands::Over) => {
                self.reset(view, at, field);
            }
            (LAP, Stands::Running) if clock.laps.len() < MOST_LAPS => clock.laps.push(now),
            _ => {}
        }
    }

    fn reset(&mut self, view: &Description, at: usize, field: &Entry) {
        let clock = &mut self.clocks[at];
        clock.stands = Stands::Fresh;
        clock.laps.clear();
        let began = Single::Number(clock.began);
        self.state.set(view, field.target, None, began);
    }

    /// One second passes for all timers that run.
    pub(crate) fn tick(&mut self, view: &Description, steps: &Steps) {
        for at in 0..self.clocks.len() {
            if self.clocks[at].stands != Stands::Running {
                continue;
            }
            let Some((field, phases)) = timer(&view.content, self.clocks[at].element) else {
                continue;
            };
            refresh(view, &mut self.state, steps);
            let now = seconds(&self.evaluator(None, steps).target(field.target));
            if phases.is_empty() || now > 1.0 {
                let step = if phases.is_empty() { 1.0 } else { -1.0 };
                let new = Single::Number((now + step).min(LONGEST));
                self.state.set(view, field.target, None, new);
                continue;
            }
            let after = self.clocks[at].phase + 1;
            let next = self.next_phase(phases, after, steps);
            let clock = &mut self.clocks[at];
            let new = match next.filter(|_| phases.len() > 1) {
                Some((phase, length)) => {
                    (clock.phase, clock.length) = (phase, length);
                    length
                }
                None => {
                    clock.stands = Stands::Over;
                    0.0
                }
            };
            self.state
                .set(view, field.target, None, Single::Number(new));
            self.state.run(view, &field.change, None, steps);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, tests::made};

    const TIMER: u16 = 1;

    /// The view, its first element shows the time as a text.
    fn with(timer: &str) -> Made {
        made(&format!(
            r#"{{"text":"{{b}}, {{a}}"}},{{"timer":"b",{timer}}}"#
        ))
    }

    fn press(made: &mut Made, part: u8) {
        made.handle(Event::Press(Id {
            element: TIMER,
            row: 0,
            part,
        }));
    }

    fn wait(made: &mut Made, seconds: u32) {
        for _ in 0..seconds {
            made.handle(Event::Time(made.state.now + 1.0));
        }
    }

    fn time(made: &Made) -> String {
        match &made.tree()[0].what {
            Shown::Text(text) => text.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn shown(made: &Made) -> Vec<Shown> {
        let Shown::Column(nodes) = &made.tree()[1].what else {
            panic!()
        };
        nodes.iter().map(|node| node.what.clone()).collect()
    }

    #[test]
    fn it_counts_down_and_stops() {
        let mut made = with(r#""label":"L","seconds":"a * 3","do":"a = a + 1""#);
        assert!(made.needs_time());
        assert_eq!(time(&made), "3, 1", "it shows its length from the start");
        wait(&mut made, 5);
        assert_eq!(time(&made), "3, 1");
        press(&mut made, RUN);
        wait(&mut made, 2);
        assert_eq!(time(&made), "1, 1");
        assert_eq!(shown(&made)[1], Shown::Big("0:01".into()));
        assert_eq!(shown(&made)[2], Shown::Progress(1.0 / 3.0));
        press(&mut made, RUN);
        wait(&mut made, 5);
        assert_eq!(time(&made), "1, 1", "it pauses");
        press(&mut made, RUN);
        wait(&mut made, 5);
        assert_eq!(time(&made), "0, 2", "it happens once");
        press(&mut made, RUN);
        wait(&mut made, 1);
        assert_eq!(time(&made), "5, 2", "it begins again with the new length");
        press(&mut made, RESET);
        assert_eq!(time(&made), "6, 2");
    }

    #[test]
    fn a_length_from_its_own_value_is_not_lost() {
        let mut made = with(r#""seconds":"b""#);
        press(&mut made, RUN);
        wait(&mut made, 1);
        assert_eq!(time(&made), "2, 1");
        press(&mut made, RESET);
        assert_eq!(time(&made), "3, 1");
    }

    #[test]
    fn it_counts_up_with_laps() {
        let mut made = with(r#""laps":true,"do":"a = 9""#);
        press(&mut made, LAP);
        press(&mut made, RUN);
        wait(&mut made, 60);
        press(&mut made, LAP);
        wait(&mut made, 5);
        press(&mut made, LAP);
        let laps = [("Lap 2", "1:08 (+0:05)"), ("Lap 1", "1:03")];
        let laps = laps.map(|(name, time)| (name.into(), time.into()));
        assert_eq!(shown(&made).last(), Some(&Shown::Facts(laps.into())));
        assert_eq!(time(&made), "68, 1");
        press(&mut made, RESET);
        assert_eq!(time(&made), "3, 1");
        assert!(!matches!(shown(&made).last(), Some(Shown::Facts(_))));
    }

    #[test]
    fn phases_take_turns_and_empty_ones_are_left_out() {
        let mut made = with(r#""phases":{"One":2,"None":"0 / 0","Two":"a"},"do":"a = a + 1""#);
        press(&mut made, RUN);
        let mut seen = Vec::new();
        for _ in 0..6 {
            let Shown::Badge(phase) = shown(&made)[1].clone() else {
                panic!()
            };
            seen.push(format!("{phase} {}", time(&made)));
            wait(&mut made, 1);
        }
        assert_eq!(
            seen,
            [
                "One 2, 1", "One 1, 1", "Two 1, 2", "One 2, 3", "One 1, 3", "Two 3, 4"
            ]
        );
    }

    #[test]
    fn a_timer_without_a_length_does_not_start() {
        for length in ["0", "0 - 5", "0 / 0", "word"] {
            let mut made = with(&format!(r#""seconds":"{length}","do":"a = 9""#));
            press(&mut made, RUN);
            wait(&mut made, 3);
            assert_eq!(time(&made), "0, 1", "{length}");
        }
    }
}
