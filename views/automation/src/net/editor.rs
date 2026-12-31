//! Draws a sentence, and the editor that it is: each part can be tapped and opens its few
//! choices below the sentence.

use alloc::{format, string::String, vec::Vec};
use evolos_elements::{
    content::Tone,
    field::{Field, NumberActions},
    flow::{At, Flow},
    font::Face,
    layout::Size,
    paint::Rect,
    scene::{Button, Look},
    select::Choice,
    style::{
        BESIDE, BODY, BUTTON, EDGE, GAP, INSET, MUTED, NEAR, PINK, RADIUS, RAISED, RAISED_MORE,
        RED, SMALL, STROKE, TEXT,
    },
};
use evolos_protocol::{PlanDoes, PlanStart, Side};

use super::{
    choices::{Row, why_not},
    dials::{Known, draw_between, draw_long, draw_other_start, draw_time, draw_words},
    draft::{Dial, Draft, DraftStep},
    kind::Kind,
    paths::Names,
    sentence::{Part, Piece},
    state::Step,
    words,
};
use crate::{
    cards::value,
    nets::About,
    state::{Action, Automation},
    view::{Scene, is_seen},
};

pub(super) const SENTENCE: Size = Size(20, 30);
/// A part of a sentence that can be tapped is a little higher than its letters.
const CHIP: i32 = 34;
const LINE_HEIGHT: i32 = 42;
/// Around the letters of a part.
const AROUND: i32 = 9;
/// The least width of one choice in a list.
const CELL: i32 = 250;
const CELL_HEIGHT: i32 = 48;
/// Nobody reads longer lines.
const CHOICES: i32 = 620;

pub(super) fn act(step: DraftStep) -> Action {
    Action::Net(Step::Draft(step))
}

/// Buttons in the middle of a line, or below each other if they are too wide.
pub(super) fn centered_buttons(scene: &mut Scene, at: At, buttons: &[Button<Action>]) -> i32 {
    let own = buttons.iter().map(|one| scene.width_of(one) + BESIDE);
    let own = own.sum::<i32>() - BESIDE;
    let left = ((at.width - own) / 2).max(0);
    scene.buttons(At::new(at.x + left, at.y, at.width - left), buttons)
}

/// Lines in the middle.
pub(super) fn centered(
    scene: &mut Scene,
    at: At,
    size: Size,
    face: Face,
    color: u32,
    text: &str,
) -> i32 {
    const MOST: usize = 12;
    if text.is_empty() {
        return 0;
    }
    let style = size.style(face);
    let lines = scene.fonts.lines(style, text, at.width as f32, MOST);
    let mut y = at.y;
    for line in lines {
        let own = scene.fonts.width(style, &line) as i32;
        let x = at.x + ((at.width - own) / 2).max(0);
        scene.text((x, y), size, face, color, &line);
        y += size.1;
    }
    y - at.y
}

/// A word, or a part that can be tapped.
struct Token<'a> {
    text: String,
    width: i32,
    piece: &'a Piece,
}

impl Automation {
    /// The sentence of a draft. Its parts open their choices.
    fn draw_pieces(&self, scene: &mut Scene, at: At, draft: &Draft, pieces: &[Piece]) -> i32 {
        let is_saving = self.nets.is_saving(About::Draft);
        let space = scene.fonts.width(SENTENCE.style(Face::Regular), " ") as i32 + 1;
        // What has no space between stays together, such as a name and its comma.
        let mut units: Vec<Vec<Token>> = Vec::new();
        let mut is_new = true;
        for piece in pieces {
            if piece.part.is_some() {
                let text = scene.shortened(
                    SENTENCE,
                    Face::Regular,
                    &piece.text,
                    at.width.min(420) - 2 * AROUND,
                );
                let width = scene.fonts.width(SENTENCE.style(Face::Regular), &text) as i32;
                let token = Token {
                    text,
                    width: width + 1 + 2 * AROUND,
                    piece,
                };
                push(&mut units, token, is_new);
                is_new = false;
                continue;
            }
            for (index, word) in piece.text.split(' ').enumerate() {
                is_new |= index > 0;
                if word.is_empty() {
                    continue;
                }
                let width = scene.fonts.width(SENTENCE.style(Face::Regular), word) as i32 + 1;
                let token = Token {
                    text: word.into(),
                    width,
                    piece,
                };
                push(&mut units, token, is_new);
                is_new = false;
            }
        }
        let mut lines: Vec<(i32, Vec<Vec<Token>>)> = Vec::new();
        for unit in units {
            let own: i32 = unit.iter().map(|token| token.width).sum();
            match lines.last_mut() {
                Some((width, line)) if *width + space + own <= at.width => {
                    *width += space + own;
                    line.push(unit);
                }
                _ => lines.push((own, Vec::from([unit]))),
            }
        }
        // Two parts can open the same choices. The keyboard comes to the first one.
        let mut seen: Vec<Part> = Vec::new();
        let mut y = at.y;
        for (width, line) in lines {
            let mut x = at.x + ((at.width - width) / 2).max(0);
            for unit in line {
                for token in unit {
                    let place = (x, y + (LINE_HEIGHT - SENTENCE.1) / 2);
                    x += token.width;
                    let Some(part) = token.piece.part else {
                        scene.text(place, SENTENCE, Face::Regular, TEXT, &token.text);
                        continue;
                    };
                    let top = y + (LINE_HEIGHT - CHIP) / 2;
                    let area = Rect::new(place.0, top, token.width, CHIP);
                    let is_first = !seen.contains(&part);
                    seen.push(part);
                    let action = (!is_saving).then_some(act(DraftStep::Open(part)));
                    self.draw_chip(scene, area, &token, draft, (part, action, is_first));
                }
                x += space;
            }
            y += LINE_HEIGHT;
        }
        y - at.y
    }

    fn draw_chip(
        &self,
        scene: &mut Scene,
        area: Rect,
        token: &Token,
        draft: &Draft,
        (part, action, is_first): (Part, Option<Action>, bool),
    ) {
        let is_hovered = match action {
            Some(action) if is_first => scene.active(area, RADIUS, action),
            Some(action) => {
                scene.hit(area, action);
                scene.hover == Some(action)
            }
            None => false,
        };
        // The date and the time have their choices in one place.
        let is_open = draft.open.map(place_of) == Some(place_of(part));
        scene.fill(area, RADIUS, if is_hovered { RAISED_MORE } else { RAISED });
        let (edge, width, color) = match (is_open, token.piece.is_open) {
            (true, _) => (PINK, STROKE, TEXT),
            (_, true) => (PINK, 1, PINK),
            _ => (EDGE, 1, TEXT),
        };
        scene.outline(area, RADIUS, edge, width);
        let place = (area.x + AROUND, area.y + (CHIP - SENTENCE.1) / 2);
        scene.text(place, SENTENCE, Face::Regular, color, &token.text);
    }

    pub(super) fn draw_said(&self, scene: &mut Scene, at: At, draft: &Draft) -> i32 {
        let pieces = self.said_of_draft(&Names::new(self), draft).pieces(true);
        self.draw_pieces(scene, at, draft, &pieces)
    }

    /// The choices of the part that is open.
    pub(super) fn draw_part_choices(
        &self,
        scene: &mut Scene,
        at: At,
        draft: &mut Draft,
        max: i32,
    ) -> i32 {
        let Some(part) = draft.open else {
            return 0;
        };
        let width = at.width.min(CHOICES);
        let narrow = At::new(at.x + (at.width - width) / 2, at.y, width);
        match part {
            Part::Start => self.draw_starts(scene, at, draft, max),
            Part::Target => self.draw_list_of(scene, at, draft, max),
            Part::Time | Part::Days => {
                let today = match draft.start {
                    Some(PlanStart::Sun { sets, after, .. }) => {
                        let day = self.today();
                        day.and_then(|day| self.by_sun(day, sets, after))
                    }
                    _ => None,
                };
                let known = Known {
                    has_clock: self.today().is_some(),
                    has_sun: self.has_sun(),
                    today: today.map(|(_, minute)| minute),
                };
                draw_time(scene, narrow, draft, &known)
            }
            Part::On => {
                let on = matches!(draft.start, Some(PlanStart::Contact { on: true, .. }));
                self.draw_on(scene, narrow, draft, on)
            }
            Part::Limit => self.draw_limit(scene, narrow, draft),
            Part::Does => {
                let is_time = draft.start.as_ref().is_some_and(PlanStart::is_time);
                let all = [
                    PlanDoes::TurnsOn,
                    PlanDoes::TurnsOff,
                    PlanDoes::Turns,
                    PlanDoes::OnFor(0),
                    PlanDoes::While,
                ];
                // A time of day is over at once.
                let all = &all[..if is_time { 4 } else { 5 }];
                let choices: Vec<Choice<Action>> = all
                    .iter()
                    .map(|&does| {
                        Choice::new(words::choice_of(does), Some(act(DraftStep::Does(does))))
                    })
                    .collect();
                let is_it = |does: &PlanDoes| {
                    core::mem::discriminant(does) == core::mem::discriminant(&draft.does)
                };
                let selected = all.iter().position(is_it);
                let width = narrow.width.min(420);
                let at = At::new(at.x + (at.width - width) / 2, at.y, width);
                scene.radio(at, words::WHAT_DOES, &choices, selected)
            }
            Part::For => draw_long(scene, narrow, draft),
            Part::Words => draw_words(scene, narrow, draft),
            Part::Between => draw_between(scene, narrow, draft),
        }
    }

    /// A time, a contact or a value.
    fn draw_starts(&self, scene: &mut Scene, at: At, draft: &mut Draft, max: i32) -> i32 {
        let kinds = [
            (Kind::Times, words::A_TIME),
            (Kind::Contacts, words::A_CONTACT),
            (Kind::Values, words::A_VALUE),
        ];
        let choices =
            kinds.map(|(kind, label)| Choice::new(label, Some(act(DraftStep::Begins(kind)))));
        let selected = kinds
            .iter()
            .position(|(kind, _)| draft.begins == Some(*kind));
        let mut own = 0;
        for (_, label) in kinds {
            own = scene.button_width(label).max(own);
        }
        let own = (own * 3).min(at.width);
        let place = At::new(at.x + (at.width - own) / 2, at.y, own);
        let mut flow = Flow::new(at);
        flow.add(|_| scene.segments(place, "", &choices, selected));
        if matches!(draft.begins, Some(Kind::Contacts | Kind::Values)) {
            let max = max - flow.height() - GAP;
            flow.add(|at| self.draw_list_of(scene, at, draft, max));
        }
        flow.height()
    }

    /// What can be chosen from everything in the net.
    fn draw_list_of(&self, scene: &mut Scene, at: At, draft: &mut Draft, max: i32) -> i32 {
        if draft.rows.is_none() {
            draft.rows = Some(self.rows_of(draft));
        }
        let mut flow = Flow::new(at);
        if Automation::needs_search(draft) {
            flow.add(|at| {
                let width = at.width.min(CHOICES);
                let at = At::new(at.x + (at.width - width) / 2, at.y, width);
                let field = Field {
                    placeholder: words::SEARCH,
                    ..Field::default()
                };
                let search = Some(act(DraftStep::Search));
                scene.field(at, &field, &mut draft.search, search)
            });
        }
        let rows = draft.rows.take().unwrap_or_default();
        if rows.is_empty() {
            let text = match (draft.search.is_blank(), draft.open, draft.begins) {
                (false, ..) => words::NOTHING_FITS,
                (_, Some(Part::Target), _) => words::NO_OUTPUTS,
                (_, _, Some(Kind::Values)) => words::NO_VALUES,
                _ => words::NO_CONTACTS,
            };
            flow.add(|at| centered(scene, at, BODY, Face::Regular, MUTED, text));
        } else {
            let names = Names::new(self);
            let height = scene.measure(|scene| self.draw_cells(scene, at, draft, &rows, &names));
            let room = (max - flow.height() - GAP).max(CELL_HEIGHT * 2);
            let mut scroll = core::mem::take(&mut draft.scroll);
            flow.add(|at| {
                if height <= room {
                    scroll.fit(height, Rect::default());
                    return self.draw_cells(scene, at, draft, &rows, &names);
                }
                let around = scene.clip;
                let area = Rect::new(at.x - NEAR, at.y, at.width + 2 * NEAR, room);
                scroll.fit(height, area.intersection(around));
                scene.clip = area.intersection(around);
                let place = At {
                    y: at.y - scroll.top,
                    ..at
                };
                self.draw_cells(scene, place, draft, &rows, &names);
                scene.clip = around;
                draw_thumb(scene, area, scroll.top, height);
                room
            });
            draft.scroll = scroll;
        }
        draft.rows = Some(rows);
        flow.height()
    }

    fn draw_cells(
        &self,
        scene: &mut Scene,
        at: At,
        draft: &Draft,
        rows: &[Row],
        names: &Names,
    ) -> i32 {
        let across = (at.width / CELL).max(1);
        let width = (at.width - (across - 1) * BESIDE) / across;
        let (mut y, mut column) = (at.y, 0);
        let mut has_unfit = false;
        for row in rows {
            if let Row::Title(name) = row {
                if column > 0 {
                    (y, column) = (y + CELL_HEIGHT, 0);
                }
                y += if y > at.y { BESIDE } else { 0 };
                if is_seen(scene, Rect::new(at.x, y, at.width, BODY.1)) {
                    let name = scene.shortened(SMALL, Face::Bold, name, at.width);
                    scene.text((at.x, y), SMALL, Face::Bold, MUTED, &name);
                }
                y += SMALL.1 + 2;
                continue;
            }
            let x = at.x + column * (width + BESIDE);
            let area = Rect::new(x, y, width, CELL_HEIGHT - 4);
            has_unfit |= self.draw_cell(scene, area, draft, row, names);
            column += 1;
            if column == across {
                (y, column) = (y + CELL_HEIGHT, 0);
            }
        }
        if column > 0 {
            y += CELL_HEIGHT;
        }
        if has_unfit {
            y += BESIDE;
            y += scene.note(At::new(at.x, y, at.width), words::ONLY_HARMLESS) + NEAR;
            let show = Button::new(
                Some(Action::ShowDevices),
                words::SHOW_DEVICE,
                Look::Outlined,
            );
            y += scene.buttons(At::new(at.x, y, at.width), &[show]);
        }
        y - at.y
    }

    /// Returns whether it is one that cannot be chosen.
    fn draw_cell(
        &self,
        scene: &mut Scene,
        area: Rect,
        draft: &Draft,
        row: &Row,
        names: &Names,
    ) -> bool {
        use evolos_protocol::Target;
        let is_target = draft.open == Some(Part::Target);
        let (step, name, about, no, is_chosen) = match row {
            Row::Title(_) => return false,
            Row::You => (
                DraftStep::You,
                words::TELL_ME.into(),
                words::TELL_ME_WHERE.into(),
                None,
                matches!(draft.target, Some(Target::You(_))),
            ),
            Row::Group(number) => {
                let name = self.groups.get(*number).map(|known| &known.group.name);
                let no = (!self.is_group_harmless(*number)).then_some(words::GROUP_MAY_HARM);
                (
                    DraftStep::Group(*number),
                    name.cloned().unwrap_or_default(),
                    String::new(),
                    no,
                    draft.target == Some(Target::Group(*number)),
                )
            }
            Row::Thing(number) => {
                let Some(one) = self.things.get(*number) else {
                    return false;
                };
                let about = match one.about() {
                    "" => one.from(),
                    about => about,
                };
                let (step, no) = if is_target {
                    (DraftStep::Output(*number), why_not(one))
                } else {
                    (DraftStep::Contact(*number), None)
                };
                // Looking for its name takes time, so only what can be seen has one.
                let is_here = is_seen(scene, area);
                let id = is_here.then(|| self.things.id_of(*number)).flatten();
                let is_chosen = id.is_some_and(|id| match (&draft.start, &draft.target) {
                    (_, Some(Target::Output(target))) if is_target => target == id,
                    (Some(PlanStart::Contact { thing, .. }), _) if !is_target => thing == id,
                    _ => false,
                });
                (step, names.of(one), about.into(), no, is_chosen)
            }
            Row::Value(number) => {
                let Some(one) = self.sensors.get(*number) else {
                    return false;
                };
                let is_chosen = matches!(&draft.start, Some(PlanStart::Value { sensor, .. }) if *sensor == one.id);
                let about = format!("{}, {}", value(one), one.from);
                (
                    DraftStep::Value(*number),
                    one.what.clone(),
                    about,
                    None,
                    is_chosen,
                )
            }
        };
        let is_hovered = match no {
            None => scene.active(area, RADIUS, act(step)),
            Some(_) => false,
        };
        if !is_seen(scene, area) {
            return no.is_some();
        }
        if no.is_none() {
            scene.fill(area, RADIUS, if is_hovered { RAISED_MORE } else { RAISED });
        }
        if is_chosen {
            scene.outline(area, RADIUS, PINK, STROKE);
        }
        let width = area.width - 2 * INSET;
        let color = if no.is_some() { MUTED } else { TEXT };
        let name = scene.shortened(BODY, Face::Regular, &name, width);
        let second = no.map_or(about, String::from);
        let height = BODY.1 + if second.is_empty() { 0 } else { SMALL.1 - 5 };
        let (x, y) = (area.x + INSET, area.y + (area.height - height) / 2);
        scene.text((x, y), BODY, Face::Regular, color, &name);
        let second = scene.shortened(SMALL, Face::Regular, &second, width);
        scene.text((x, y + BODY.1 - 5), SMALL, Face::Regular, MUTED, &second);
        no.is_some()
    }

    /// Whether it goes on or off, in the words that fit to it.
    fn draw_on(&self, scene: &mut Scene, at: At, draft: &Draft, on: bool) -> i32 {
        let Some(PlanStart::Contact { thing, .. }) = &draft.start else {
            return 0;
        };
        let choices = [true, false].map(|on| {
            let thing = thing.clone();
            let begins = self.begins(Some(&PlanStart::Contact { thing, on }));
            Choice::new(words::begins(begins), Some(act(DraftStep::On(on))))
        });
        let own = (scene
            .button_width(choices[0].label)
            .max(scene.button_width(choices[1].label))
            * 2)
        .min(at.width);
        let mut flow = Flow::new(at);
        let place = At::new(at.x + (at.width - own) / 2, at.y, own);
        flow.add(|_| scene.segments(place, "", &choices, Some(usize::from(!on))));
        flow.add(|at| draw_other_start(scene, at));
        flow.height()
    }

    fn draw_limit(&self, scene: &mut Scene, at: At, draft: &mut Draft) -> i32 {
        let Some(PlanStart::Value { sensor, side, .. }) = &draft.start else {
            return 0;
        };
        let known = self.sensors.find(sensor).map(|(_, one)| one);
        let sides = [(true, words::ABOVE), (false, words::BELOW)];
        let choices =
            sides.map(|(above, label)| Choice::new(label, Some(act(DraftStep::Above(above)))));
        let selected = usize::from(*side == Side::Below);
        let limits = draft.limits();
        let actions = NumberActions {
            less: act(DraftStep::Turn(Dial::Limit, false)),
            write: act(DraftStep::Dial(Dial::Limit)),
            more: act(DraftStep::Turn(Dial::Limit, true)),
        };
        let mut flow = Flow::new(at);
        flow.add(|at| {
            let own = scene
                .button_width(words::ABOVE)
                .max(scene.button_width(words::BELOW))
                * 2;
            let unit = known.map_or("", |one| one.unit.as_str());
            let word = scene.fonts.width(BODY.style(Face::Regular), unit) as i32 + 1;
            let all = own + GAP + 220 + BESIDE + word;
            let x = at.x + ((at.width - all) / 2).max(0);
            scene.segments(At::new(x, at.y, own), "", &choices, Some(selected));
            let field = Field::default();
            let left = x + own + GAP;
            let place = At::new(left, at.y, (at.x + at.width - left).min(220));
            scene.number(place, &field, &mut draft.number, limits, Some(actions));
            let place = (left + 220 + BESIDE, at.y + (BUTTON - BODY.1) / 2);
            scene.text(place, BODY, Face::Regular, TEXT, unit);
            BUTTON
        });
        if let Some(one) = known.filter(|one| one.thousandths.is_some()) {
            let now = words::now(&value(one));
            flow.near(|at| centered(scene, at, SMALL, Face::Regular, MUTED, &now));
        }
        flow.add(|at| draw_other_start(scene, at));
        flow.height()
    }

    /// Everything below the sentence that is not a choice.
    pub(super) fn draw_draft_end(&self, scene: &mut Scene, at: At, draft: &Draft) -> i32 {
        let is_saving = self.nets.is_saving(About::Draft);
        let mut flow = Flow::new(at);
        for (is_true, text) in [
            (draft.is_new_elsewhere, words::CHANGED_ELSEWHERE),
            (draft.is_gone, words::REMOVED_ELSEWHERE),
            (draft.was_left, words::NOT_SAVED_YET),
            (self.nets.is_not_saved(About::Draft), words::NOT_SAVED),
        ] {
            if is_true {
                flow.near(|at| {
                    let width = at.width.min(CHOICES);
                    let at = At::new(at.x + (at.width - width) / 2, at.y, width);
                    scene.alert(at, Tone::Warning, "", text)
                });
            }
        }
        let why_not = self.why_not_draft(draft);
        let may = !is_saving && why_not.is_none();
        let buttons = [
            Button::new(
                may.then_some(act(DraftStep::Save)),
                words::SAVE,
                Look::Strong,
            ),
            Button::new(
                (!is_saving).then_some(act(DraftStep::Cancel)),
                words::CANCEL,
                Look::Outlined,
            ),
        ];
        flow.add(|at| centered_buttons(scene, at, &buttons));
        let note = match (why_not, &draft.start) {
            _ if is_saving => words::SAVING,
            (Some(why), _) => why,
            (None, Some(PlanStart::Once { .. })) if draft.does == PlanDoes::Tells => {
                words::TELLS_ONCE
            }
            (None, Some(PlanStart::Once { .. })) => words::ONCE_ON,
            (None, Some(PlanStart::At { .. } | PlanStart::Sun { .. })) => words::WHILE_ON,
            (None, _) => words::WHILE_ON_SLOW,
        };
        flow.near(|at| centered(scene, at, SMALL, Face::Regular, MUTED, note));
        flow.height()
    }
}

fn push<'a>(units: &mut Vec<Vec<Token<'a>>>, token: Token<'a>, is_new: bool) {
    match units.last_mut().filter(|_| !is_new) {
        Some(unit) => unit.push(token),
        None => units.push(Vec::from([token])),
    }
}

/// The days are chosen beside the time.
fn place_of(part: Part) -> Part {
    match part {
        Part::Days => Part::Time,
        part => part,
    }
}

/// Shows how much of a list is scrolled away.
pub(super) fn draw_thumb(scene: &mut Scene, area: Rect, top: i32, content: i32) {
    use evolos_elements::style::SCROLLBAR;
    if content <= area.height {
        return;
    }
    let height = (area.height * area.height / content).max(BUTTON);
    let y = (area.height - height) * top / (content - area.height);
    let bar = Rect::new(area.right() - SCROLLBAR, area.y + y, SCROLLBAR, height);
    scene.fill(bar, SCROLLBAR / 2, EDGE);
}

/// In a list on a small screen, and for what is wrong.
pub(super) const fn color_of(is_red: bool) -> u32 {
    if is_red { RED } else { TEXT }
}
