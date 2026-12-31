//! The choices of a part that is a time, a day or a length: large numbers to turn and to
//! write, and buttons for what people choose most.

use alloc::{format, vec::Vec};
use evolos_elements::{
    field::{Field, NumberActions},
    flow::{At, Flow},
    font::Face,
    icon::Icon,
    layout::Size,
    paint::Rect,
    scene::{Button, Look},
    select::Choice,
    style::{
        BESIDE, BODY, BUTTON, EDGE, GAP, MUTED, NEAR, PINK, RADIUS, RAISED, RAISED_MORE, SMALL,
        STROKE, TEXT,
    },
};
use evolos_protocol::{EVERY_DAY, PlanDoes, PlanStart, WORKDAYS};

use super::{
    draft::{Dial, Draft, DraftStep},
    editor::{act, centered, centered_buttons},
    sentence::Part,
    words,
};
use crate::{state::Action, view::Scene};

/// Large enough for a finger, and to be read from far away.
const NUMBER: Size = Size(34, 44);
const DIAL: (i32, i32) = (64, 52);
/// The width of "90 minutes before sunset".
const SUN: i32 = 260;

/// The way from a time to a contact, and back.
pub(super) fn draw_other_start(scene: &mut Scene, at: At) -> i32 {
    let other = Some(act(DraftStep::Open(Part::Start)));
    let done = Some(act(DraftStep::Done));
    let buttons = [
        Button::new(done, words::DONE, Look::Outlined),
        Button::new(other, words::OTHER_START, Look::Quiet),
    ];
    centered_buttons(scene, at, &buttons)
}

/// A large hour and a large minute.
fn draw_clock(scene: &mut Scene, (x, y): (i32, i32), minute: u16, dials: [Dial; 2]) -> i32 {
    let mut left = x;
    for (dial, number) in dials.into_iter().zip([minute / 60, minute % 60]) {
        let button = |scene: &mut Scene, x, up| {
            let icon = if up { Icon::Plus } else { Icon::Minus };
            let step = Some(act(DraftStep::Turn(dial, up)));
            let rect = Rect::new(x, y + (DIAL.1 - BUTTON) / 2, BUTTON, BUTTON);
            scene.shortened_button(rect, &Button::new(step, "", Look::Quiet).icon(icon));
        };
        if !dial.is_hour() {
            let place = (left, y + (DIAL.1 - NUMBER.1) / 2 - 2);
            scene.text(place, NUMBER, Face::Bold, TEXT, ":");
            left += 14;
        }
        button(scene, left, false);
        left += BUTTON + 2;
        let area = Rect::new(left, y, DIAL.0, DIAL.1);
        let write = act(DraftStep::Dial(dial));
        let is_hovered = scene.active(area, RADIUS, write);
        scene.fill(area, RADIUS, if is_hovered { RAISED_MORE } else { RAISED });
        let has_focus = scene.focus == Some(write);
        let (edge, width) = if has_focus { (PINK, STROKE) } else { (EDGE, 1) };
        scene.outline(area, RADIUS, edge, width);
        let text = format!("{number:02}");
        let own = scene.fonts.width(NUMBER.style(Face::Bold), &text) as i32;
        let place = (
            area.x + (DIAL.0 - own) / 2,
            area.y + (DIAL.1 - NUMBER.1) / 2,
        );
        scene.text(place, NUMBER, Face::Bold, TEXT, &text);
        left += DIAL.0 + 2;
        button(scene, left, true);
        left += BUTTON;
    }
    left - x
}

/// The width of a clock.
const CLOCK: i32 = 2 * (2 * BUTTON + DIAL.0 + 4) + 14;

/// What the view knows about the place of the person.
pub(super) struct Known {
    /// Without a clock, nobody knows which day the next one is, so there is no single time.
    pub has_clock: bool,
    pub has_sun: bool,
    /// When the sun does today what the draft wants.
    pub today: Option<u16>,
}

pub(super) fn draw_time(scene: &mut Scene, at: At, draft: &Draft, known: &Known) -> i32 {
    let (days, is_once) = match draft.start {
        Some(PlanStart::At { days, .. } | PlanStart::Sun { days, .. }) => (days, false),
        Some(PlanStart::Once { day, .. }) => (1 << words::weekday(day.into()), true),
        _ => return 0,
    };
    let mut flow = Flow::new(at);
    if known.has_sun {
        flow.add(|at| draw_sun_or_clock(scene, at, draft));
    }
    match draft.start {
        Some(PlanStart::At { minute, .. } | PlanStart::Once { minute, .. }) => {
            flow.add(|at| {
                let x = at.x + ((at.width - CLOCK) / 2).max(0);
                draw_clock(scene, (x, at.y), minute, [Dial::Hour, Dial::Minute]);
                DIAL.1
            });
        }
        Some(PlanStart::Sun { sets, after, .. }) => {
            flow.add(|at| draw_sun(scene, at, &words::by_sun(sets, after)));
            if let Some(minute) = known.today {
                let text = words::today_at(minute);
                flow.near(|at| centered(scene, at, SMALL, Face::Regular, MUTED, &text));
            }
        }
        _ => {}
    }
    flow.add(|at| draw_days(scene, at, days, is_once, known.has_clock));
    flow.add(|at| draw_other_start(scene, at));
    flow.height()
}

fn draw_sun_or_clock(scene: &mut Scene, at: At, draft: &Draft) -> i32 {
    let choices = [
        (DraftStep::Clock, words::TIME_OF_DAY),
        (DraftStep::Sun(false), words::SUNRISE),
        (DraftStep::Sun(true), words::SUNSET),
    ];
    let selected = match draft.start {
        Some(PlanStart::Sun { sets, .. }) => 1 + usize::from(sets),
        _ => 0,
    };
    let mut own = 0;
    for (_, label) in choices {
        own = scene.button_width(label).max(own);
    }
    let own = (own * choices.len() as i32).min(at.width);
    let place = At::new(at.x + (at.width - own) / 2, at.y, own);
    let choices = choices.map(|(did, label)| Choice::new(label, Some(act(did))));
    scene.segments(place, "", &choices, Some(selected))
}

/// Earlier, how it is now, and later.
fn draw_sun(scene: &mut Scene, at: At, text: &str) -> i32 {
    let own = SUN.min(at.width - 2 * (BUTTON + NEAR));
    let x = at.x + (at.width - own) / 2;
    let area = Rect::new(x, at.y, own, DIAL.1);
    for (up, icon, x) in [
        (false, Icon::Minus, x - NEAR - BUTTON),
        (true, Icon::Plus, x + own + NEAR),
    ] {
        let step = Some(act(DraftStep::Turn(Dial::Sun, up)));
        let rect = Rect::new(x, at.y + (DIAL.1 - BUTTON) / 2, BUTTON, BUTTON);
        scene.shortened_button(rect, &Button::new(step, "", Look::Quiet).icon(icon));
    }
    let turn = act(DraftStep::Dial(Dial::Sun));
    let is_hovered = scene.active(area, RADIUS, turn);
    scene.fill(area, RADIUS, if is_hovered { RAISED_MORE } else { RAISED });
    let has_focus = scene.focus == Some(turn);
    let (edge, width) = if has_focus { (PINK, STROKE) } else { (EDGE, 1) };
    scene.outline(area, RADIUS, edge, width);
    let text = scene.shortened(BODY, Face::Bold, text, own - 2 * NEAR);
    let width = scene.fonts.width(BODY.style(Face::Bold), &text) as i32;
    let place = (x + (own - width) / 2, at.y + (DIAL.1 - BODY.1) / 2);
    scene.text(place, BODY, Face::Bold, TEXT, &text);
    DIAL.1
}

fn draw_days(scene: &mut Scene, at: At, days: u8, is_once: bool, has_clock: bool) -> i32 {
    const DAY: i32 = 56;
    const SPACE: i32 = 4;
    let day = DAY.min((at.width - 6 * SPACE) / 7);
    let mut x = at.x + ((at.width - 7 * day - 6 * SPACE) / 2).max(0);
    for (index, name) in (0..).zip(words::DAYS) {
        let area = Rect::new(x, at.y, day, BUTTON);
        x += day + SPACE;
        let is_on = days >> index & 1 == 1;
        toggle(scene, area, name, is_on, act(DraftStep::Day(index)));
    }
    let look = |is_it| if is_it { Look::Filled } else { Look::Quiet };
    let again = [
        (EVERY_DAY, words::ALL_DAYS),
        (WORKDAYS, words::WORKING_DAYS),
    ]
    .map(|(set, label)| {
        let step = Some(act(DraftStep::Days(set)));
        Button::new(step, label, look(set == days && !is_once))
    });
    let once = Button::new(Some(act(DraftStep::Once)), words::ONLY_ONCE, look(is_once));
    let once = (has_clock || is_once).then_some(once);
    let buttons: Vec<Button<Action>> = again.into_iter().chain(once).collect();
    let place = At::new(at.x, at.y + BUTTON + NEAR, at.width);
    BUTTON + NEAR + centered_buttons(scene, place, &buttons)
}

/// Something small that is chosen or not.
pub(super) fn toggle(scene: &mut Scene, area: Rect, label: &str, is_on: bool, action: Action) {
    use evolos_elements::style::ON_PINK;
    let is_hovered = scene.active(area, RADIUS, action);
    let (ground, color) = match (is_on, is_hovered) {
        (true, _) => (Some(PINK), ON_PINK),
        (_, true) => (Some(RAISED_MORE), TEXT),
        _ => (None, TEXT),
    };
    match ground {
        Some(ground) => scene.fill(area, RADIUS, ground),
        None => scene.outline(area, RADIUS, EDGE, 1),
    }
    let label = scene.shortened(BODY, Face::Regular, label, area.width - NEAR);
    let own = scene.fonts.width(BODY.style(Face::Regular), &label) as i32;
    let place = (
        area.x + (area.width - own) / 2,
        area.y + (area.height - BODY.1) / 2,
    );
    scene.text(place, BODY, Face::Regular, color, &label);
}

pub(super) fn draw_long(scene: &mut Scene, at: At, draft: &mut Draft) -> i32 {
    let buttons = words::LENGTHS.map(|(seconds, label)| {
        let look = if draft.does == PlanDoes::OnFor(seconds) {
            Look::Filled
        } else {
            Look::Outlined
        };
        Button::new(Some(act(DraftStep::Long(seconds))), label, look)
    });
    let limits = draft.limits();
    let actions = NumberActions {
        less: act(DraftStep::Turn(Dial::Long, false)),
        write: act(DraftStep::Dial(Dial::Long)),
        more: act(DraftStep::Turn(Dial::Long, true)),
    };
    let mut flow = Flow::new(at);
    flow.add(|at| {
        let (first, second) = buttons.split_at(4);
        let first = centered_buttons(scene, at, first) + BESIDE;
        let next = At {
            y: at.y + first,
            ..at
        };
        first + centered_buttons(scene, next, second)
    });
    flow.add(|at| {
        let own = 220.min(at.width);
        let place = At::new(at.x + (at.width - own) / 2, at.y, own);
        let field = Field {
            label: words::HOW_LONG,
            ..Field::default()
        };
        scene.number(place, &field, &mut draft.number, limits, Some(actions))
    });
    flow.add(|at| {
        let done = Button::new(Some(act(DraftStep::Done)), words::DONE, Look::Outlined);
        centered_buttons(scene, at, &[done])
    });
    flow.height()
}

/// What EvolOS tells the person.
pub(super) fn draw_words(scene: &mut Scene, at: At, draft: &mut Draft) -> i32 {
    let mut flow = Flow::new(at);
    flow.add(|at| {
        let field = Field {
            label: words::YOUR_WORDS,
            ..Field::default()
        };
        let write = Some(act(DraftStep::Words));
        scene.field(at, &field, &mut draft.words, write)
    });
    flow.add(|at| {
        let done = Button::new(Some(act(DraftStep::Done)), words::DONE, Look::Outlined);
        centered_buttons(scene, at, &[done])
    });
    flow.height()
}

pub(super) fn draw_between(scene: &mut Scene, at: At, draft: &Draft) -> i32 {
    let Some((from, to)) = draft.between else {
        return 0;
    };
    let both = [
        (words::FROM, from, [Dial::FromHour, Dial::FromMinute]),
        (words::TO, to, [Dial::ToHour, Dial::ToMinute]),
    ];
    let mut flow = Flow::new(at);
    flow.add(|at| {
        let is_beside = 2 * CLOCK + 2 * GAP <= at.width;
        let own = if is_beside {
            2 * CLOCK + 2 * GAP
        } else {
            CLOCK
        };
        let x = at.x + ((at.width - own) / 2).max(0);
        for (index, (label, minute, dials)) in (0..).zip(both) {
            let (x, y) = if is_beside {
                (x + index * (CLOCK + 2 * GAP), at.y)
            } else {
                (x, at.y + index * (SMALL.1 + DIAL.1 + BESIDE))
            };
            scene.text((x + BUTTON + 2, y), SMALL, Face::Regular, MUTED, label);
            draw_clock(scene, (x, y + SMALL.1), minute, dials);
        }
        let one = SMALL.1 + DIAL.1;
        if is_beside { one } else { 2 * one + BESIDE }
    });
    flow.add(|at| {
        let buttons = [
            Button::new(Some(act(DraftStep::Done)), words::DONE, Look::Outlined),
            Button::new(Some(act(DraftStep::AnyTime)), words::ANY_TIME, Look::Quiet),
        ];
        centered_buttons(scene, at, &buttons)
    });
    flow.height()
}
