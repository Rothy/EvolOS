//! How much memory a view can need.

#![allow(
    clippy::missing_const_for_thread_local,
    reason = "Clippy overlooks the const on Windows"
)]

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

use evolos_elements::{font::Fonts, paint::Rect};

use crate::{Made, Screen};

struct Counting;

// Other tests run at the same time.
thread_local! {
    static NOW: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: Everything goes to the allocator of the system.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let now = NOW.get().wrapping_add(layout.size());
        NOW.set(now);
        PEAK.set(PEAK.get().max(now));
        // SAFETY: The caller keeps the rules of `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        NOW.set(NOW.get().wrapping_sub(layout.size()));
        // SAFETY: The caller keeps the rules of `dealloc`.
        unsafe { System.dealloc(place, layout) }
    }
}

#[global_allocator]
static HEAP: Counting = Counting;

/// A cell has 40 MiB for its view, the pictures and the letters. The chat tries
/// a new view in parts beside the conversation.
const MOST: usize = 8 << 20;

/// A long text, and as many rows as a view can begin with. More follow.
fn view(row: &str, new: &str, content: &str) -> String {
    let words = "ab ".repeat(660);
    let rows = vec![row; 100].join(",");
    let more = format!("rows.push({new});").repeat(40);
    format!(
        r#"{{"title":"T","values":{{"a":1,"t":"{words}","rows":[{rows}]}},"every second":"{more}","content":[{content}]}}"#
    )
}

fn often(element: &str, count: usize) -> String {
    vec![element; count].join(",")
}

fn plain(content: &str) -> String {
    view(r#"{"x":0}"#, "{x: count(rows)}", content)
}

fn in_rows(element: &str, count: usize) -> String {
    let content = often(element, count);
    plain(&format!(r#"{{"list":"rows","content":[{content}]}}"#))
}

fn pairs(count: usize, name: &str, value: &str) -> String {
    let pairs: Vec<_> = (0..count)
        .map(|at| format!(r#""{name}{at}":"{value}""#))
        .collect();
    pairs.join(",")
}

/// From the description to the picture, also while rows are added.
fn needed(text: &str) -> usize {
    let mut fonts = Fonts::new();
    let before = NOW.get();
    PEAK.set(before);
    let view = evolos_views::check(text).unwrap_or_else(|refused| panic!("{refused:?}"));
    let mut screen = Screen::new(Made::new(view, 0.0, 1));
    for second in 1..13 {
        screen.tick(f64::from(second));
        screen.view(&mut fonts, Rect::new(0, 0, 1024, 700));
        screen.step(true);
    }
    PEAK.get() - before
}

#[test]
fn the_largest_views_fit_into_their_cells() {
    let options: Vec<_> = (0..30).map(|option| format!(r#""{option}""#)).collect();
    let choice = |look| {
        let options = options.join(",");
        let choice =
            format!(r#"{{"choice":"a","label":"","look":"{look}","options":[{options}]}}"#);
        in_rows(&choice, 125)
    };
    let card = format!(
        r#"{{"card":"C","content":[{}]}}"#,
        often(r#"{"button":"B","do":"a = 1"}"#, 25)
    );
    let facts = format!(r#"{{"facts":{{{}}}}}"#, pairs(24, "", "{t}"));
    let table = format!(r#"{{"table":"rows","columns":{{{}}}}}"#, pairs(24, "", ""));
    let entries = often(r#"{"entries":"rows"}"#, 190);
    let row = format!("{{{}}}", pairs(16, "f", "y"));
    let views = [
        ("radio", choice("radio")),
        ("menu", choice("menu")),
        ("buttons", in_rows(r#"{"button":"B","do":"a = 1"}"#, 190)),
        ("texts", in_rows(r#"{"text":"{t}"}"#, 190)),
        ("empty texts", in_rows(r#"{"text":""}"#, 190)),
        ("inputs", in_rows(r#"{"input":"t"}"#, 190)),
        ("long inputs", in_rows(r#"{"input":"t","lines":9}"#, 190)),
        ("numbers", in_rows(r#"{"number":"a"}"#, 190)),
        ("facts", in_rows(&facts, 60)),
        ("cards", in_rows(&card, 7)),
        ("tables", plain(&often(&table, 80))),
        (
            "charts",
            plain(&often(
                r#"{"chart":"rows","label":"{item.x}","amount":"1"}"#,
                190,
            )),
        ),
        ("entries", plain(&entries)),
        (
            "entries with many fields",
            view(&row, "{f1: t}", &often(r#"{"entries":"rows"}"#, 100)),
        ),
        (
            "one text",
            plain(&format!(r#"{{"text":"{}"}}"#, "{t}".repeat(600))),
        ),
        (
            "sums",
            plain(&often(
                &format!(r#"{{"text":"{{1{}}}"}}"#, " + 1".repeat(90)),
                60,
            )),
        ),
    ];
    let mut most = 0;
    for (name, view) in &views {
        let needed = needed(view);
        println!("{name}: {} KiB for {} bytes", needed >> 10, view.len());
        most = most.max(needed);
    }
    assert!(most < MOST, "{} KiB", most >> 10);
}
