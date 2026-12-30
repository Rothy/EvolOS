//! What holds for every element.

use std::time::{Duration, Instant};

use crate::{
    content::{Align, Tone},
    editor::Editor,
    field::{Field, Limits, NumberActions},
    flow::{At, Flow, Row, Scroll},
    font::Fonts,
    icon::Icon,
    list::{Column, Entry},
    paint::{Item, Picture, Rect},
    scene::{Button, Look, Scene},
    select::{Choice, Menu},
    style::{DIALOG, GROUND, MARGIN},
};

type Element = for<'a, 'b> fn(&'a mut Scene<'b, u32>, At, &'a str, Option<u32>) -> i32;

const LIMITS: Limits = Limits {
    least: 0.0,
    most: 10.0,
    step: 1.0,
};

fn choices(text: &str, action: Option<u32>) -> [Choice<'_, u32>; 3] {
    [0, 1, 2].map(|index| Choice::new(text, action.map(|action| action + index)))
}

fn field(text: &str) -> Field<'_> {
    Field {
        label: text,
        placeholder: text,
        error: text,
    }
}

fn number(scene: &mut Scene<u32>, at: At, text: &str, action: Option<u32>) -> i32 {
    let mut editor = Editor::line(20_000);
    editor.set(text);
    let actions = action.map(|action| NumberActions {
        less: action,
        write: action + 1,
        more: action + 2,
    });
    scene.number(at, &field(text), &mut editor, LIMITS, actions)
}

fn written(scene: &mut Scene<u32>, at: At, text: &str, action: Option<u32>, lines: u16) -> i32 {
    let mut editor = Editor::new(20_000);
    editor.set(text);
    scene.long_field(at, &field(text), lines, &mut editor, action)
}

fn entry(text: &str, action: Option<u32>) -> Entry<'_, u32> {
    Entry {
        title: text,
        detail: text,
        trailing: text,
        badge: Some((Tone::Warning, text)),
        button: Some(Button::new(
            action.map(|action| action + 1),
            text,
            Look::Outlined,
        )),
        is_selected: true,
        action,
    }
}

/// Every element, and whether it fills its height to the edge.
const ELEMENTS: [(&str, bool, Element); 30] = [
    ("title", false, |s, at, t, _| s.heading(at, 1, t)),
    ("heading", false, |s, at, t, _| s.heading(at, 2, t)),
    ("small heading", false, |s, at, t, _| s.heading(at, 3, t)),
    ("body", false, |s, at, t, _| s.body(at, t)),
    ("note", false, |s, at, t, _| s.note(at, t)),
    ("divider", true, |s, at, _, _| s.divider(at)),
    ("alert", true, |s, at, t, _| s.alert(at, Tone::Info, t, t)),
    ("badge", true, |s, at, t, _| s.badge(at, Tone::Success, t)),
    ("badges", true, |s, at, t, _| {
        s.badges(at, Tone::Plain, &[t, "One", "Two"])
    }),
    ("progress", true, |s, at, t, _| s.progress(at, t, 0.5)),
    ("facts", false, |s, at, t, _| {
        s.facts(at, &[(t, t), ("Name", "Value")])
    }),
    ("empty", false, |s, at, t, a| {
        s.empty(at, t, t, &[Button::new(a, t, Look::Strong)])
    }),
    ("chart", false, |s, at, t, _| {
        s.chart(at, &[(t, 3.0), ("One", -2.5), ("Two", f64::NAN)], t)
    }),
    ("clock", false, |s, at, t, _| s.clock(at, t, Align::Center)),
    ("buttons", true, |s, at, t, a| {
        let looks = [Look::Strong, Look::Outlined, Look::Danger, Look::Filled];
        let button = |look| Button::new(a, t, look).icon(Icon::Trash);
        s.buttons(at, &looks.map(button))
    }),
    ("field", false, |s, at, t, a| {
        let mut editor = Editor::line(20_000);
        editor.set(t);
        s.field(at, &Field::default(), &mut editor, a)
    }),
    ("long field", false, |s, at, t, a| written(s, at, t, a, 3)),
    ("number", false, number),
    ("counter", true, |s, at, t, a| {
        s.counter(at, t, "12", a, a.map(|action| action + 1))
    }),
    ("slider", false, |s, at, t, a| {
        s.slider(at, t, 3.0, LIMITS, t, a)
    }),
    ("select", true, |s, at, t, a| {
        s.select(at, t, &choices(t, a), Some(0), a, None)
    }),
    ("checkbox", false, |s, at, t, a| s.checkbox(at, t, true, a)),
    ("switch", false, |s, at, t, a| s.switch(at, t, false, a)),
    ("radio", false, |s, at, t, a| {
        s.radio(at, t, &choices(t, a), Some(1))
    }),
    ("segments", false, |s, at, t, a| {
        s.segments(at, t, &choices(t, a), Some(1))
    }),
    ("tabs", true, |s, at, t, a| s.tabs(at, &choices(t, a), 1)),
    ("section", false, |s, at, t, a| {
        s.section(at, t, true, a, |s, at| s.body(at, t))
    }),
    ("list", false, |s, at, t, a| s.list(at, &[entry(t, a); 2])),
    ("table", false, |s, at, t, _| {
        let column = |align| Column {
            title: t,
            align,
            weight: 1,
        };
        let columns = [Align::Start, Align::Center, Align::End].map(column);
        s.table(at, &columns, &[&[t, t, t] as &[&str], &[t]])
    }),
    ("card", true, |s, at, t, a| {
        s.card(at, t, |s, at| {
            let mut row = Row::new(at, &[1, 2]);
            row.add(|at| s.body(at, t));
            row.add(|at| s.checkbox(at, t, true, a));
            row.height()
        })
    }),
];

fn long() -> String {
    "many words and more ".repeat(500)
}

fn texts() -> [String; 6] {
    [
        String::new(),
        " \n ".into(),
        "Some words".into(),
        "Straßenverkehrsordnung Παράδειγμα κειμένου".into(),
        "x".repeat(10_000),
        long(),
    ]
}

/// The first and the last line that shows something, and the same for columns.
fn extent(items: &[Item], fonts: &mut Fonts, size: (i32, i32)) -> Option<Rect> {
    let mut picture = Picture::new(size.0, size.1);
    picture.pixels.fill(GROUND);
    picture.paint(items, picture.whole(), fonts);
    let mut extent = Rect::default();
    for (row, y) in picture.pixels.chunks(size.0 as usize).zip(0..) {
        let is_drawn = |pixel: &u32| *pixel != GROUND;
        let Some(first) = row.iter().position(is_drawn) else {
            continue;
        };
        let last = row.iter().rposition(is_drawn).unwrap_or(first);
        let line = Rect::new(first as i32, y, (last - first) as i32 + 1, 1);
        extent = extent.union(line);
    }
    (!extent.is_empty()).then_some(extent)
}

#[test]
fn the_height_is_what_is_drawn() {
    const EDGE: i32 = 60;
    // Below the last line of a text, there is space for letters such as g.
    const BELOW_TEXT: i32 = 18;
    let mut fonts = Fonts::new();
    for (name, fills, draw) in ELEMENTS {
        for text in &texts()[..4] {
            for width in [40, 130, 300, 900] {
                let whole = Rect::new(0, 0, width + 2 * EDGE, 100_000);
                let mut scene = Scene::new(&mut fonts, whole);
                let height = draw(&mut scene, At::new(EDGE, EDGE, width), text, None);
                let drawn = scene.finish();
                let case = format!("{name} {text:?} {width}");
                let size = (whole.width, height + 2 * EDGE);
                let Some(extent) = extent(&drawn.items, &mut fonts, size) else {
                    assert_eq!(height, 0, "{case}");
                    continue;
                };
                let end = EDGE + height;
                assert!(extent.y >= EDGE - 1, "{case} begins at {}", extent.y);
                assert!(extent.bottom() <= end, "{case}: {} {end}", extent.bottom());
                let below = if fills { 0 } else { BELOW_TEXT.max(height / 5) };
                let missing = end - extent.bottom();
                // Too little space or text may leave the end empty.
                let may_be_empty = width < 300 || text.trim().is_empty();
                assert!(may_be_empty || missing <= below, "{case} leaves {missing}");
                assert!(extent.x >= EDGE - 3, "{case} begins at {}", extent.x);
                let right = extent.right() - EDGE - width;
                assert!(right <= 3 || width == 40, "{case} is {right} too wide");
            }
        }
    }
}

#[test]
fn nothing_leaves_its_part_of_the_screen() {
    let clip = Rect::new(30, 40, 200, 90);
    let mut fonts = Fonts::new();
    for (name, _, draw) in ELEMENTS {
        for text in texts() {
            for width in [0, 1, 40, 300, 900] {
                for y in [-60, 45, 125] {
                    let whole = Rect::new(0, 0, 400, 300);
                    let mut scene = Scene::new(&mut fonts, whole);
                    scene.focus = Some(1);
                    let at = At::new(20, y, width);
                    scene.within(clip, |scene| draw(scene, at, &text, Some(1)));
                    let drawn = scene.finish();
                    let inside = |area: Rect| area.intersection(clip) == area;
                    let items = drawn.items.iter().map(|item| item.visible);
                    let hits = drawn.hits.iter().map(|hit| hit.0);
                    assert!(items.chain(hits).all(inside), "{name} {width}");
                }
            }
        }
    }
}

#[test]
fn what_cannot_be_used_has_no_hit() {
    let mut fonts = Fonts::new();
    let whole = Rect::new(0, 0, 600, 600);
    let mut usable = 0;
    for (name, _, draw) in ELEMENTS {
        let mut count = |action| {
            let mut scene = Scene::new(&mut fonts, whole);
            draw(&mut scene, At::new(20, 20, 500), "Text", action);
            let drawn = scene.finish();
            assert_eq!(drawn.hits.len(), drawn.stops.len(), "{name}");
            drawn.hits.len()
        };
        assert_eq!(count(None), 0, "{name}");
        usable += usize::from(count(Some(1)) > 0);
    }
    assert_eq!(usable, 16);
}

#[test]
fn the_focus_can_be_seen() {
    let mut fonts = Fonts::new();
    let whole = Rect::new(0, 0, 600, 900);
    for (name, _, draw) in ELEMENTS {
        let mut paint = |focus| {
            let mut scene = Scene::new(&mut fonts, whole);
            scene.focus = focus;
            draw(&mut scene, At::new(20, 20, 500), "Text", Some(1));
            let drawn = scene.finish();
            let mut picture = Picture::new(whole.width, whole.height);
            picture.paint(&drawn.items, whole, &mut fonts);
            (picture.pixels, drawn.stops)
        };
        let (plain, stops) = paint(None);
        for stop in stops {
            assert!(paint(Some(stop.action)).0 != plain, "{name}");
        }
    }
}

#[test]
fn any_input_is_drawn_in_time() {
    let mut fonts = Fonts::new();
    let whole = Rect::new(0, 0, 800, 600);
    for (name, _, draw) in ELEMENTS {
        for text in [long(), "x".repeat(10_000), "\n".repeat(10_000)] {
            for width in [0, 40, 700] {
                let start = Instant::now();
                let mut scene = Scene::new(&mut fonts, whole);
                draw(&mut scene, At::new(20, 20, width), &text, Some(1));
                scene.finish();
                let time = start.elapsed();
                assert!(time < Duration::from_secs(1), "{name} {width}: {time:?}");
            }
        }
    }
}

#[test]
fn any_number_can_be_drawn() {
    const NUMBERS: [f64; 8] = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::MIN,
        -0.0,
        5e-324,
        1e18,
    ];
    let mut fonts = Fonts::new();
    let whole = Rect::new(0, 0, 400, 400);
    let mut picture = Picture::new(400, 400);
    for value in NUMBERS {
        for least in NUMBERS {
            let limits = Limits {
                least,
                most: value,
                step: least,
            };
            let mut scene = Scene::new(&mut fonts, whole);
            let at = At::new(20, 20, 300);
            let mut flow = Flow::new(at);
            flow.add(|at| scene.progress(at, "", value));
            flow.add(|at| scene.slider(at, "", value, limits, "", Some(1)));
            flow.add(|at| number(&mut scene, at, "1e999", Some(2)));
            flow.add(|at| scene.chart(at, &[("One", value), ("Two", least)], "%"));
            assert!(flow.height() < 400);
            let drawn = scene.finish();
            for item in &drawn.items {
                let area = item.visible;
                assert!(area.x >= 16 && area.right() <= 324, "{value} {least}");
            }
            picture.paint(&drawn.items, whole, &mut fonts);
        }
    }
}

#[test]
fn only_visible_rows_are_drawn() {
    const COUNT: usize = 5000;
    let mut fonts = Fonts::new();
    let whole = Rect::new(0, 0, 800, 600);
    let entries: Vec<Entry<u32>> = (0..COUNT)
        .map(|index| entry("Row", Some(index as u32 * 2)))
        .collect();
    let rows: Vec<[&str; 3]> = vec![["One", "Two", "Three"]; COUNT];
    let column = Column {
        title: "Title",
        align: Align::End,
        weight: 1,
    };
    let bars = vec![("Row", 1.0); COUNT];
    let mut scroll = Scroll::default();
    for top in [0, 100_000, i32::MAX] {
        for element in 0..3 {
            let start = Instant::now();
            let mut scene = Scene::new(&mut fonts, whole);
            scroll.by(top);
            scene.scroll(whole, 700, &mut scroll, |scene, at| match element {
                0 => scene.list(at, &entries),
                1 => scene.table(at, &[column; 3], &rows),
                _ => scene.chart(at, &bars, ""),
            });
            let drawn = scene.finish();
            let time = start.elapsed();
            assert!(time < Duration::from_millis(500), "{element}: {time:?}");
            assert!(drawn.items.len() > 50 && drawn.items.len() < 200);
            assert!(scroll.limit > COUNT as i32 * 30);
            assert_eq!(drawn.stops.len(), [2 * COUNT, 0, 0][element]);
        }
    }
}

#[test]
fn a_dialog_fits_and_covers_the_rest() {
    let mut fonts = Fonts::new();
    for (width, height) in [(1024, 768), (300, 200), (30, 30), (0, 0)] {
        let whole = Rect::new(0, 0, width, height);
        for text in ["Short", &long()] {
            let mut scene = Scene::new(&mut fonts, whole);
            scene.buttons(At::new(0, 0, 100), &[Button::new(Some(1), "", Look::Quiet)]);
            let mut scroll = Scroll::default();
            scene.dialog(text, &mut scroll, |scene, at| {
                let mut flow = Flow::new(at);
                flow.add(|at| scene.body(at, text));
                flow.add(|at| scene.buttons(at, &[Button::new(Some(2), "Go on", Look::Strong)]));
                flow.height()
            });
            let drawn = scene.finish();
            assert!(drawn.stops.iter().all(|stop| stop.action == 2));
            assert_eq!(drawn.stops.len(), 1);
            assert!(scroll.area.width <= DIALOG && scroll.area.height <= height);
            let is_short = text == "Short" && width == 1024;
            assert!(!is_short || (scroll.limit == 0 && drawn.hits.len() == 1));
            assert!(text == "Short" || width == 0 || scroll.limit > 0);
        }
    }
}

#[test]
fn the_foot_of_a_dialog_stays_in_its_place() {
    let mut fonts = Fonts::new();
    for (height, is_fixed) in [(768, true), (120, false)] {
        let mut scene = Scene::new(&mut fonts, Rect::new(0, 0, 1024, height));
        let mut scroll = Scroll::default();
        let body = |scene: &mut Scene<i32>, at: At| {
            let mut flow = Flow::new(at);
            for number in 0..40 {
                let button = Button::new(Some(number), "Show", Look::Quiet);
                flow.add(|at| scene.buttons(at, &[button]));
            }
            flow.height()
        };
        scene.dialog_with_foot(600, "Title", &mut scroll, body, |scene, at| {
            scene.buttons(at, &[Button::new(Some(99), "Back", Look::Outlined)])
        });
        let drawn = scene.finish();
        assert!(scroll.limit > 0 && scroll.area.width == 600);
        assert_eq!(drawn.stops.len(), 41);
        assert_eq!(drawn.hits.iter().any(|(_, action)| *action == 99), is_fixed);
        if is_fixed {
            assert!(drawn.stops[40].area.y >= scroll.area.bottom());
        }
    }
}

#[test]
fn a_toast_stays_at_the_lower_edge() {
    let mut fonts = Fonts::new();
    for (width, height) in [(1024, 768), (200, 300), (30, 30), (0, 0)] {
        let whole = Rect::new(0, 0, width, height);
        for text in texts() {
            for close in [None, Some(1)] {
                let mut scene = Scene::new(&mut fonts, whole);
                scene.toast(Tone::Success, &text, close);
                let drawn = scene.finish();
                let inside = |item: &Item| item.visible.intersection(whole) == item.visible;
                assert!(drawn.items.iter().all(inside));
                if width > 100 && !text.trim().is_empty() {
                    let areas = drawn.items.iter().map(|item| item.visible);
                    let all = areas.fold(Rect::default(), Rect::union);
                    assert!((height - MARGIN - all.bottom()).abs() <= 3, "{all:?}");
                    assert!(
                        all.height < 160 && all.width <= width - 2 * MARGIN + 6,
                        "{all:?}"
                    );
                    assert_eq!(drawn.hits.len(), usize::from(close.is_some()));
                }
            }
        }
    }
}

#[test]
fn an_open_list_needs_no_place() {
    let mut fonts = Fonts::new();
    let whole = Rect::new(0, 0, 400, 400);
    let choices = choices("Choice", Some(10));
    let mut height = |menu: Option<&mut Menu>| {
        let mut scene = Scene::new(&mut fonts, whole);
        let at = At::new(20, 20, 300);
        scene.select(at, "Label", &choices, None, Some(1), menu)
    };
    assert_eq!(height(None), height(Some(&mut Menu::new(None))));
}
