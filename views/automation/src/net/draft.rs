//! An automation that a person makes or changes, until it is saved. Each part of its
//! sentence opens a few choices.

use alloc::{string::String, vec::Vec};
use evolos_elements::{
    editor::{Edit, Editor},
    field::{Limits, number_text},
    flow::Scroll,
    font::Fonts,
};
use evolos_protocol::{
    KnownPlan, LONGEST, MAX_TOLD, MINUTES_OF_DAY, MOST_FROM_SUN, Plan, PlanDoes, PlanStart, Target,
};

use super::{choices::Row, kind::Kind, sentence::Part, state::Step, words};
use crate::state::Action;

/// Letters in the search and in a number.
const MOST_LETTERS: usize = 40;
/// Letters that EvolOS tells. Four bytes are the longest letter.
const MOST_TOLD: usize = MAX_TOLD / 4;
const MOST_DIGITS: usize = 10;
/// Minutes for one click.
const MINUTES: u16 = 5;
/// The same before and after sunset.
const BY_SUN: i16 = 15;

/// A number that a person can turn and write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dial {
    Hour,
    Minute,
    FromHour,
    FromMinute,
    ToHour,
    ToMinute,
    /// How long before or after sunrise or sunset.
    Sun,
    /// How long something stays on, in minutes.
    Long,
    Limit,
}

/// What a person does with a draft. A thing, a value and a group have their number in this
/// view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftStep {
    /// Shows the choices of a part, or no longer.
    Open(Part),
    /// Times, contacts or values as a start.
    Begins(Kind),
    Contact(u32),
    Value(u32),
    Output(u32),
    Group(u32),
    /// The person hears of it.
    You,
    /// Goes to what EvolOS tells them, to write it.
    Words,
    On(bool),
    Above(bool),
    Does(PlanDoes),
    Turn(Dial, bool),
    /// Goes to a number, to write it.
    Dial(Dial),
    /// Turns one day on or off. Monday is 0.
    Day(u8),
    Days(u8),
    /// Only one time, on the next day that fits.
    Once,
    /// At sunset, or at sunrise.
    Sun(bool),
    /// At a time of day, and not by the sun.
    Clock,
    Long(u32),
    AnyTime,
    Done,
    Search,
    Save,
    Cancel,
}

pub(crate) struct Draft {
    pub net: u32,
    /// The plan that it changes, as it was.
    pub before: Option<(u32, Plan)>,
    pub start: Option<PlanStart>,
    pub between: Option<(u16, u16)>,
    pub target: Option<Target>,
    pub does: PlanDoes,
    runs: bool,
    pub open: Option<Part>,
    /// Which starts the choices show.
    pub begins: Option<Kind>,
    pub number: Editor,
    pub search: Editor,
    pub words: Editor,
    pub scroll: Scroll,
    /// What can be chosen. `None` after a change, until somebody looks.
    pub(super) rows: Option<Vec<Row>>,
    /// The last digits went here, and so many.
    typed: Option<(Dial, u8)>,
    /// What went to the cell last.
    pub sent: Option<Plan>,
    pub is_new_elsewhere: bool,
    pub is_gone: bool,
    /// The person used Enter to save it.
    pub has_keyboard: bool,
    /// How it was before the person did something with it.
    base: Settings,
    /// The times of "between" are only a first idea, until the person agrees.
    only_looks: bool,
    /// The person wanted to begin something else, and this is not saved yet.
    pub was_left: bool,
}

type Settings = (
    Option<PlanStart>,
    Option<(u16, u16)>,
    Option<Target>,
    PlanDoes,
);

impl Draft {
    pub fn new(net: u32) -> Draft {
        Draft {
            net,
            before: None,
            start: None,
            between: None,
            target: None,
            does: PlanDoes::TurnsOn,
            runs: true,
            open: None,
            begins: None,
            number: Editor::line(MOST_DIGITS),
            search: Editor::line(MOST_LETTERS),
            words: Editor::line(MOST_TOLD),
            scroll: Scroll::default(),
            rows: None,
            typed: None,
            sent: None,
            is_new_elsewhere: false,
            is_gone: false,
            has_keyboard: false,
            base: (None, None, None, PlanDoes::TurnsOn),
            only_looks: false,
            was_left: false,
        }
    }

    fn settings(&self) -> Settings {
        let between = self.between.filter(|_| !self.only_looks);
        let (start, target) = (self.start.clone(), self.target.clone());
        (start, between, target, self.does)
    }

    /// What it says now is not from the hand of the person.
    pub fn begin_here(&mut self) {
        self.base = self.settings();
    }

    /// Whether the person has changed something in it by hand.
    pub fn has_work(&self) -> bool {
        self.settings() != self.base
    }

    /// Whether something else may not take its place without a word.
    pub fn is_in_the_way(&self) -> bool {
        self.has_work() || self.before.is_some() && !self.is_untouched()
    }

    /// Shows from when to when it could count.
    pub fn suggest_between(&mut self, times: (u16, u16)) {
        if self.open == Some(Part::Between) && self.between.is_none() {
            (self.between, self.only_looks) = (Some(times), true);
        }
    }

    /// The person agrees to the times that they see.
    pub fn agree(&mut self) {
        self.only_looks = false;
    }

    pub fn of(known: &KnownPlan) -> Draft {
        let mut draft = Draft::new(known.plan.net);
        draft.before = Some((known.number, known.plan.clone()));
        draft.take(&known.plan);
        draft
    }

    pub fn take(&mut self, plan: &Plan) {
        self.start = Some(plan.start.clone());
        self.between = plan.between;
        self.target = Some(plan.target.clone());
        (self.does, self.runs) = (plan.does, plan.runs);
    }

    /// The number of the plan that it changes.
    pub fn number(&self) -> Option<u32> {
        self.before.as_ref().map(|(number, _)| *number)
    }

    /// `None` as long as something is missing.
    pub fn plan(&self) -> Option<Plan> {
        Some(Plan {
            net: self.net,
            start: self.start.clone()?,
            between: self.between,
            target: self.target.clone()?,
            does: self.does,
            runs: self.runs,
        })
    }

    /// Whether the person has done nothing with it.
    pub fn is_untouched(&self) -> bool {
        match &self.before {
            Some((_, before)) => self.plan().as_ref() == Some(before),
            None => self.start.is_none() && self.target.is_none(),
        }
    }

    /// The first part that is still missing.
    pub fn missing(&self) -> Option<Part> {
        match (&self.start, &self.target) {
            (None, _) => Some(Part::Start),
            (_, None) => Some(Part::Target),
            // A time says nothing about why.
            (Some(start), Some(Target::You(words))) if start.is_time() && words.is_empty() => {
                Some(Part::Words)
            }
            _ => None,
        }
    }

    /// Something is switched, and nobody is told.
    pub fn switch(&mut self, target: Target) {
        self.target = Some(target);
        if self.does == PlanDoes::Tells {
            self.does = PlanDoes::TurnsOn;
        }
    }

    /// The person is told, and nothing is switched. What they wrote stays.
    pub fn tell_you(&mut self) {
        if !matches!(self.target, Some(Target::You(_))) {
            self.target = Some(Target::You(String::new()));
        }
        self.does = PlanDoes::Tells;
    }

    pub fn edit_words(&mut self, fonts: &mut Fonts, edit: Edit) {
        self.words.edit(fonts, edit);
        if let Some(Target::You(words)) = &mut self.target {
            *words = self.words.text().trim().into();
        }
    }

    pub fn show(&mut self, part: Option<Part>) {
        if part != Some(Part::Between) && core::mem::take(&mut self.only_looks) {
            self.between = None;
        }
        (self.open, self.typed, self.rows) = (part, None, None);
        self.search.clear();
        self.scroll = Scroll::default();
        self.begins = match (&self.start, part) {
            (
                Some(PlanStart::At { .. } | PlanStart::Once { .. } | PlanStart::Sun { .. }),
                Some(Part::Start),
            ) => Some(Kind::Times),
            (Some(PlanStart::Contact { .. }), Some(Part::Start)) => Some(Kind::Contacts),
            (Some(PlanStart::Value { .. }), Some(Part::Start)) => Some(Kind::Values),
            _ => None,
        };
        if let (Some(Part::Words), Some(Target::You(words))) = (part, &self.target) {
            self.words.set(words);
        }
        self.write_number();
    }

    /// Puts the number of the open part into its field.
    fn write_number(&mut self) {
        let value = match (self.open, self.does, &self.start) {
            (Some(Part::For), PlanDoes::OnFor(seconds), _) => f64::from(seconds) / 60.0,
            (Some(Part::Limit), _, Some(PlanStart::Value { at, .. })) => f64::from(*at) / 1000.0,
            _ => return,
        };
        self.number.set(&number_text(value));
    }

    pub fn begin_with(&mut self, start: PlanStart) {
        if start.is_time() {
            // A time of day is only a moment.
            self.between = None;
            if self.does == PlanDoes::While {
                self.does = PlanDoes::TurnsOn;
            }
        }
        self.start = Some(start);
    }

    /// The minute of the day that belongs to a dial.
    fn minute(&mut self, dial: Dial) -> Option<&mut u16> {
        match (dial, &mut self.start, &mut self.between) {
            (
                Dial::Hour | Dial::Minute,
                Some(PlanStart::At { minute, .. } | PlanStart::Once { minute, .. }),
                _,
            ) => Some(minute),
            (Dial::FromHour | Dial::FromMinute, _, Some((from, _))) => Some(from),
            (Dial::ToHour | Dial::ToMinute, _, Some((_, to))) => Some(to),
            _ => None,
        }
    }

    pub fn turn(&mut self, dial: Dial, up: bool) {
        self.typed = None;
        if let Dial::Long | Dial::Limit = dial {
            let limits = self.limits();
            let edit = if up { Edit::Up } else { Edit::Down };
            let value = limits.read(&self.number.text());
            let value = limits.edit(value.unwrap_or_default(), edit);
            self.number.set(&number_text(value));
            return self.read_number();
        }
        self.agree();
        if let (Dial::Sun, Some(PlanStart::Sun { after, .. })) = (dial, &mut self.start) {
            let next = if up {
                (after.div_euclid(BY_SUN) + 1) * BY_SUN
            } else {
                (*after - 1).div_euclid(BY_SUN) * BY_SUN
            };
            let most = MOST_FROM_SUN as i16;
            *after = next.clamp(-most, most);
            return;
        }
        let is_hour = dial.is_hour();
        let Some(minute) = self.minute(dial) else {
            return;
        };
        // It goes on with the next hour, and after midnight with the morning.
        let next = match (is_hour, up) {
            (true, true) => *minute + 60,
            (true, false) => *minute + MINUTES_OF_DAY - 60,
            (false, true) => (*minute / MINUTES + 1) * MINUTES,
            (false, false) => (*minute + MINUTES_OF_DAY).div_ceil(MINUTES) * MINUTES - MINUTES,
        };
        *minute = next % MINUTES_OF_DAY;
    }

    /// One digit on a clock. Two of them are a number. Returns the dial that comes next, if
    /// this one is full.
    pub fn digit(&mut self, dial: Dial, digit: u16) -> Option<Dial> {
        self.agree();
        let before = self.typed.take();
        let is_second = before == Some((dial, 1));
        let is_hour = dial.is_hour();
        let minute = self.minute(dial)?;
        let (hours, minutes) = (*minute / 60, *minute % 60);
        let (old, most) = if is_hour { (hours, 24) } else { (minutes, 60) };
        let both = old * 10 + digit;
        let is_both = is_second && both < most;
        let new = if is_both { both } else { digit };
        *minute = if is_hour {
            new * 60 + minutes
        } else {
            hours * 60 + new
        };
        // No second digit fits after a 3 in the hours.
        if is_both || new * 10 >= most {
            return dial.next();
        }
        self.typed = Some((dial, 1));
        None
    }

    /// The numbers that make sense in the open field.
    pub fn limits(&self) -> Limits {
        match self.open {
            Some(Part::For) => Limits {
                least: 0.1,
                most: f64::from(LONGEST / 60),
                step: 1.0,
            },
            _ => {
                let at = match self.start {
                    Some(PlanStart::Value { at, .. }) => at.saturating_abs(),
                    _ => 0,
                };
                Limits {
                    least: -2_000_000.0,
                    most: 2_000_000.0,
                    // Light and pressure have large numbers.
                    step: if at >= 200_000 { 10.0 } else { 1.0 },
                }
            }
        }
    }

    /// Whether the field has a number that makes sense.
    pub fn has_number(&self) -> bool {
        let has_field = matches!(self.open, Some(Part::For | Part::Limit));
        !has_field || self.limits().read(&self.number.text()).is_some()
    }

    fn read_number(&mut self) {
        let Some(value) = self.limits().read(&self.number.text()) else {
            return;
        };
        match (self.open, &mut self.start) {
            (Some(Part::For), _) => {
                let seconds = (value * 60.0 + 0.5) as u32;
                self.does = PlanDoes::OnFor(seconds.clamp(1, LONGEST));
            }
            (Some(Part::Limit), Some(PlanStart::Value { at, .. })) => {
                let half = if value < 0.0 { -0.5 } else { 0.5 };
                *at = (value * 1000.0 + half) as i32;
            }
            _ => {}
        }
    }

    pub fn edit_number(&mut self, fonts: &mut Fonts, edit: Edit) {
        self.number.edit(fonts, edit);
        self.read_number();
    }
}

/// The next day on which this minute is still to come. With `weekday`, only one with this
/// name counts. `now` is the day since 1970 and its minute.
pub(super) fn next_day(now: (u32, u16), minute: u16, weekday: Option<u8>) -> u32 {
    let (today, passed) = now;
    let is_it = |day: &u32| {
        let name = words::weekday(u64::from(*day));
        weekday.is_none_or(|weekday| usize::from(weekday) == name)
            && (*day > today || minute > passed)
    };
    (today..=today + 7).find(is_it).unwrap_or(today)
}

impl Dial {
    pub fn is_hour(self) -> bool {
        matches!(self, Dial::Hour | Dial::FromHour | Dial::ToHour)
    }

    fn next(self) -> Option<Dial> {
        match self {
            Dial::Hour => Some(Dial::Minute),
            Dial::FromHour => Some(Dial::FromMinute),
            Dial::FromMinute => Some(Dial::ToHour),
            Dial::ToHour => Some(Dial::ToMinute),
            _ => None,
        }
    }
}

impl Draft {
    /// After the last choice of a part. Returns where the keyboard goes.
    pub fn go_on(&mut self, from: Part) -> Option<Action> {
        let part = self.missing();
        self.show(part);
        Some(step(match part {
            Some(Part::Words) => DraftStep::Words,
            Some(part) => DraftStep::Open(part),
            None => DraftStep::Open(from),
        }))
    }

    pub fn things_changed(&mut self) {
        self.rows = None;
    }
}

pub(super) const fn step(step: DraftStep) -> Action {
    Action::Net(Step::Draft(step))
}
