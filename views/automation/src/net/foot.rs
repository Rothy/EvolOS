//! Draws what stands below the net: the sentence of what a person has selected, how it goes
//! with it, and what they can do.

use alloc::{string::String, vec::Vec};
use evolos_elements::{
    flow::{At, Flow, Scroll},
    font::Face,
    paint::Rect,
    scene::{Button, Look},
    style::{AMBER, BODY, GAP, INSET, LINE, MARGIN, MUTED, RADIUS, RAISED_MORE, RED, SMALL, TEXT},
};
use evolos_protocol::{PlanDoes, PlanStart, PlanState};

use super::{
    draft::Draft,
    editor::{SENTENCE, centered, centered_buttons, color_of},
    model::{Mood, Path, Source, State},
    state::Step,
    words,
};
use crate::{
    nets::About,
    state::{Action, Automation},
    view::{Scene, is_seen},
};

/// So high for whatever a person selects, so that the net stands still between two of them.
const FOOT: i32 = 176;
/// In percent of the page, with the choices of a draft.
const MOST: i32 = 58;
/// Lines of text wider than this are hard to read.
const WIDE: i32 = 920;
/// The choices of a list have more than one column.
const WIDEST: i32 = 1080;
const ROW: i32 = 32;

impl Automation {
    /// Below the net. Returns the height that it takes from it.
    pub(super) fn foot_of(&mut self, scene: &mut Scene, whole: Rect) -> i32 {
        let most = whole.height * MOST / 100;
        let Some(draft) = self.draft_taken() else {
            let most = whole.height * 2 / 5;
            if self.net.selected.is_some() || !self.net.meant().is_empty() {
                return FOOT.min(most);
            }
            let at = columns(whole, WIDE);
            let height = scene.measure(|scene| self.draw_meant(scene, at));
            return (height + 2 * GAP).min(most);
        };
        let mut draft = draft;
        let at = columns(whole, WIDEST);
        let inner = columns(whole, WIDE);
        let height = scene.measure(|scene| {
            let said = self.draw_said(scene, inner, &draft);
            let choices = self.draw_part_choices(scene, at, &mut draft, i32::MAX / 4);
            let end = self.draw_draft_end(scene, inner, &draft);
            said + choices + end + if choices > 0 { GAP } else { 0 } + GAP + 2 * GAP
        });
        self.net.draft = Some(draft);
        height.min(most).max(FOOT.min(most))
    }

    /// The draft of this net, to change it while it is drawn.
    pub(super) fn draft_taken(&mut self) -> Option<Draft> {
        self.draft()?;
        self.net.draft.take()
    }

    pub(super) fn draw_foot(&mut self, scene: &mut Scene, area: Rect) {
        scene.fill(Rect::new(area.x, area.y, area.width, 1), 0, LINE);
        if let Some(mut draft) = self.draft_taken() {
            self.draw_draft(scene, area, &mut draft);
            self.net.draft = Some(draft);
            return;
        }
        let at = columns(area, WIDE);
        let mut scroll = core::mem::take(&mut self.net.foot);
        let around = scene.clip;
        let clip = area.intersection(around);
        scene.clip = clip;
        let height = scene.measure(|scene| self.draw_meant(scene, at));
        scroll.fit(height + 2 * GAP, clip);
        let y = area.y
            + if scroll.limit > 0 {
                GAP - scroll.top
            } else {
                (area.height - height) / 2
            };
        self.draw_meant(scene, At { y, ..at });
        super::editor::draw_thumb(scene, area, scroll.top, height + 2 * GAP);
        scene.clip = around;
        self.net.foot = scroll;
    }

    fn draw_draft(&self, scene: &mut Scene, area: Rect, draft: &mut Draft) {
        let (at, inner) = (columns(area, WIDEST), columns(area, WIDE));
        let mut y = area.y + GAP;
        y += self.draw_said(scene, At { y, ..inner }, draft);
        let end = scene.measure(|scene| self.draw_draft_end(scene, inner, draft));
        let bottom = area.bottom() - GAP - end;
        let room = bottom - y - 2 * GAP;
        if draft.open.is_some() && room > 0 {
            let place = At { y: y + GAP, ..at };
            let around = scene.clip;
            scene.clip = Rect::new(area.x, y, area.width, bottom - y).intersection(around);
            self.draw_part_choices(scene, place, draft, room);
            scene.clip = around;
        }
        self.draw_draft_end(scene, At { y: bottom, ..inner }, draft);
    }

    /// What a person has selected. In the middle, or as part of a list.
    pub(super) fn draw_meant(&self, scene: &mut Scene, at: At) -> i32 {
        let model = &self.net.model;
        let meant = self.net.meant();
        match meant[..] {
            [] => self.draw_no_path(scene, at),
            [path] => self.draw_path(scene, at, &model.paths[path], true),
            _ => {
                let mut flow = Flow::new(at);
                let name = self.selected_end().map_or("", |end| &end.name);
                let title = words::several(meant.len(), name);
                flow.add(|at| centered(scene, at, SMALL, Face::Regular, MUTED, &title));
                flow.near(|at| {
                    let mut y = at.y;
                    // Below each other, and together in the middle.
                    let widths = meant.iter().map(|&path| {
                        let text = row_of(&model.paths[path]);
                        scene.fonts.width(BODY.style(Face::Regular), &text) as i32
                    });
                    let width = widths.max().unwrap_or_default() + 2 * INSET + 2;
                    let width = width.min(at.width);
                    let x = at.x + (at.width - width) / 2;
                    for &path in &meant {
                        self.draw_row(scene, Rect::new(x, y, width, ROW), &model.paths[path]);
                        y += ROW;
                    }
                    y - at.y
                });
                flow.add(|at| {
                    let new = self.new_button();
                    centered_buttons(scene, at, &[new])
                });
                flow.height()
            }
        }
    }

    pub(super) fn new_button(&self) -> Button<'static, Action> {
        let may = self.may_change_nets() && !self.nets.is_full();
        let new = may.then_some(Action::Net(Step::New));
        Button::new(new, words::NEW, Look::Outlined)
    }

    /// Nothing is selected, or something that has no automation yet.
    fn draw_no_path(&self, scene: &mut Scene, at: At) -> i32 {
        let model = &self.net.model;
        let mut flow = Flow::new(at);
        let text = match self.selected_end() {
            Some(end) => words::unused(&end.name),
            None if model.paths.is_empty() => {
                let has_things = model.places.iter().any(|place| place.has_things);
                if has_things {
                    words::NOTHING.into()
                } else {
                    words::NOTHING_IN_NET.into()
                }
            }
            None if !model.paths.iter().any(|path| self.net.shows(path)) => {
                words::NOTHING_HERE.into()
            }
            None => String::new(),
        };
        flow.add(|at| centered(scene, at, BODY, Face::Regular, MUTED, &text));
        let new = self.new_button();
        flow.add(|at| centered_buttons(scene, at, &[new]));
        let why = match (self.nets.is_full(), self.may_change_nets()) {
            (true, _) => words::FULL,
            (_, false) => words::NOT_NOW,
            _ => "",
        };
        flow.near(|at| centered(scene, at, SMALL, Face::Regular, MUTED, why));
        flow.height()
    }

    /// One line for each automation, to pick one.
    pub(super) fn draw_row(&self, scene: &mut Scene, area: Rect, path: &Path) {
        let is_hovered = scene.active(area, RADIUS, Action::Net(Step::Pick(path.source)));
        if !is_seen(scene, area) {
            return;
        }
        if is_hovered {
            scene.fill(area, RADIUS, RAISED_MORE);
        }
        let text = row_of(path);
        let mood = path.state.mood();
        let color = if mood == Mood::Pale {
            MUTED
        } else {
            color_of(mood == Mood::Red)
        };
        let text = scene.shortened(BODY, Face::Regular, &text, area.width - 2 * INSET);
        let place = (area.x + INSET, area.y + (area.height - BODY.1) / 2);
        scene.text(place, BODY, Face::Regular, color, &text);
    }

    /// One automation: its sentence, how it goes, and what a person can do.
    pub(super) fn draw_path(&self, scene: &mut Scene, at: At, path: &Path, has_new: bool) -> i32 {
        let mut flow = Flow::new(at);
        let plan = match path.source {
            Source::Plan(number) => Some(number),
            _ => None,
        };
        let is_asked = plan.is_some() && self.net.asked == plan;
        if is_asked {
            flow.add(|at| centered(scene, at, SENTENCE, Face::Bold, TEXT, words::REMOVE_IT));
        }
        let text = path.sentence();
        flow.near(|at| centered(scene, at, SENTENCE, Face::Regular, TEXT, &text));
        if is_asked {
            let ask = |asked| Some(Action::Net(Step::AskToRemove(asked)));
            let buttons = [
                Button::new(ask(false), words::KEEP, Look::Outlined),
                Button::new(Some(Action::Net(Step::Remove)), words::REMOVE, Look::Danger),
            ];
            flow.add(|at| centered_buttons(scene, at, &buttons));
            return flow.height();
        }
        let (color, how) = self.how_it_goes(path);
        flow.near(|at| centered(scene, at, SMALL, Face::Regular, color, &how));
        let buttons = self.buttons_of(path, plan, has_new);
        flow.add(|at| centered_buttons(scene, at, &buttons));
        flow.height()
    }

    fn buttons_of(
        &self,
        path: &Path,
        plan: Option<u32>,
        has_new: bool,
    ) -> Vec<Button<'static, Action>> {
        let button = |step, label, look| Button::new(Some(Action::Net(step)), label, look);
        let mut buttons = Vec::new();
        let Some(number) = plan else {
            buttons.push(button(Step::ShowThing, words::SHOW_THING, Look::Outlined));
            if has_new {
                buttons.push(self.new_button());
            }
            return buttons;
        };
        let is_removed = self.nets.is_saving(About::Gone(number));
        let is_busy = is_removed || self.nets.is_saving(About::Runs(number));
        let may = self.may_change_nets() && !is_removed;
        let may = |mut button: Button<'static, Action>, is_free: bool| {
            button.action = button.action.filter(|_| may && is_free);
            button
        };
        let change = button(Step::Change, words::CHANGE, Look::Outlined);
        buttons.push(may(change, true));
        if let State::Plan(PlanState::MayHarm | PlanState::NotAllowed) = path.state {
            let show = Some(Action::ShowDevices);
            buttons.push(Button::new(show, words::SHOW_DEVICE, Look::Outlined));
        }
        let is_tried = self.nets.is_tried(number);
        let try_it = button(Step::Try, words::TRY, Look::Outlined);
        // Only the device knows the value there, and it does this already.
        let is_left_alone = self.nets.plan(number).is_some_and(|known| {
            known.state == PlanState::OnDevice && known.plan.does == PlanDoes::While
        });
        buttons.push(may(try_it, !is_tried && !is_left_alone));
        let runs = self.nets.plan(number).is_some_and(|known| known.plan.runs);
        let label = if runs { words::STOP } else { words::RUN };
        let run = button(Step::Runs(!runs), label, Look::Outlined);
        buttons.push(may(run, !is_busy));
        let remove = button(Step::AskToRemove(true), words::REMOVE, Look::Quiet);
        buttons.push(may(remove, true));
        if has_new {
            let look = Look::Quiet;
            buttons.push(Button {
                look,
                ..self.new_button()
            });
        }
        buttons
    }

    /// The last run and the next one, or why there is none.
    pub(super) fn how_it_goes(&self, path: &Path) -> (u32, String) {
        let clock = self.net.clock(self.now);
        let Source::Plan(number) = path.source else {
            let state = words::state(&path.state, &clock);
            let color = if path.state.mood() == Mood::Red {
                RED
            } else {
                MUTED
            };
            let state = state.map_or(String::new(), |state| words::it(&state));
            return (color, state);
        };
        let Some(known) = self.nets.plan(number) else {
            return (MUTED, String::new());
        };
        for (is_true, color, text) in [
            (
                self.nets.is_saving(About::Gone(number)),
                MUTED,
                words::SAVING,
            ),
            (
                self.nets.is_saving(About::Runs(number)),
                MUTED,
                words::SAVING,
            ),
            (
                self.nets.is_not_saved(About::Runs(number)),
                AMBER,
                words::NOT_CHANGED,
            ),
            (
                self.nets.is_not_saved(About::Gone(number)),
                AMBER,
                words::NOT_REMOVED,
            ),
            (self.nets.is_tried(number), MUTED, words::TRYING),
        ] {
            if is_true {
                return (color, text.into());
            }
        }
        let why_not = words::why_not(known.state);
        // What is wrong now says more than what was wrong the last time.
        let last = known
            .last
            .filter(|last| why_not.is_none() || last.result.is_none_or(|result| result.is_ok()));
        let last = last.map(|last| words::last(last.at, last.result, &clock));
        let next = match known.plan.start {
            PlanStart::At { .. } | PlanStart::Sun { .. } if why_not.is_none() => {
                let next = self.next_time(&known.plan.start).zip(self.today());
                next.map(|(next, today)| words::next(next, today))
            }
            PlanStart::Once { .. } if why_not.is_none() && last.is_none() => {
                Some(match known.plan.does {
                    PlanDoes::Tells => words::TELLS_ONCE.into(),
                    _ => words::ONCE_ON.into(),
                })
            }
            _ => None,
        };
        let texts = [why_not.map(String::from), last, next];
        let texts: Vec<String> = texts.into_iter().flatten().collect();
        let color = if path.state.mood() == Mood::Red {
            RED
        } else {
            MUTED
        };
        (color, texts.join(" "))
    }

    /// The draft in a list, where everything scrolls together.
    pub(super) fn draw_small_draft(&self, scene: &mut Scene, at: At, draft: &mut Draft) -> i32 {
        draft.scroll = Scroll::default();
        let mut flow = Flow::new(at);
        flow.add(|at| self.draw_said(scene, at, draft));
        flow.add(|at| self.draw_part_choices(scene, at, draft, i32::MAX / 4));
        flow.add(|at| self.draw_draft_end(scene, at, draft));
        flow.height()
    }
}

/// The sentence, as it is in a list.
fn row_of(path: &Path) -> String {
    let text = path.sentence();
    match path.state {
        State::Plan(PlanState::Stopped) => words::stopped(&text),
        _ => text,
    }
}

/// A column in the middle.
fn columns(area: Rect, most: i32) -> At {
    let width = most.min(area.width - 2 * MARGIN).max(1);
    At::new(area.x + (area.width - width) / 2, area.y + GAP, width)
}
