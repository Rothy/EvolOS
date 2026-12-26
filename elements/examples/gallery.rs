//! Writes pictures of all elements, to check their look without starting EvolOS:
//! `cargo run -p evolos-elements --example gallery --target <your PC> -- <folder>`

use std::{
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use evolos_elements::{
    content::{Align, Tone},
    editor::{Edit, Editor},
    field::{Field, Limits, NumberActions},
    flow::{At, Flow, Row, Scroll},
    font::{Face, Fonts, Style},
    icon::Icon,
    list::{Column, Entry},
    outline::{Outline, Point},
    paint::{Picture, Rect, Shape, damage},
    scene::{Button, Drawn, Look, Scene as AnyScene},
    select::{Choice, Menu},
    style::{AMBER, BLUE, EDGE, GROUND, LINE, LIVING, MUTED, PINK, RAISED, RED, SMALL, TEXT},
};

type Scene<'a> = AnyScene<'a, u32>;

const WIDTH: i32 = 1100;
const LONG: &str = "Grundstücksverkehrsgenehmigungszuständigkeitsübertragungsverordnung";
const SENTENCE: &str = "This text explains the part below it in one or two short sentences, so that \
nobody has to guess what a choice means before making it.";

const PERCENT: Limits = Limits {
    least: 0.0,
    most: 100.0,
    step: 5.0,
};

/// Different actions, without names.
struct Actions(u32);

impl Actions {
    fn next(&mut self) -> Option<u32> {
        self.0 += 1;
        Some(self.0)
    }

    fn choices<'a>(&mut self, labels: &[&'a str]) -> Vec<Choice<'a, u32>> {
        let labels = labels.iter();
        labels
            .map(|label| Choice::new(label, self.next()))
            .collect()
    }
}

fn editor(text: &str) -> Editor {
    let mut editor = Editor::new(5000);
    editor.set(text);
    editor
}

fn field<'a>(label: &'a str, placeholder: &'a str, error: &'a str) -> Field<'a> {
    Field {
        label,
        placeholder,
        error,
    }
}

fn texts(scene: &mut Scene, at: At) -> i32 {
    let mut to = Actions(0);
    let mut flow = Flow::new(at);
    flow.add(|at| scene.heading(at, 1, "Text and messages"));
    flow.near(|at| scene.body(at, SENTENCE));
    flow.apart(|at| {
        let mut row = Row::new(at, &[1, 1]);
        row.add(|at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.heading(at, 2, "A part of a page"));
            flow.near(|at| scene.body(at, SENTENCE));
            flow.add(|at| scene.heading(at, 3, "A smaller part"));
            flow.near(|at| scene.body(at, LONG));
            flow.near(|at| scene.note(at, "A note is less important than the text."));
            flow.add(|at| scene.divider(at));
            flow.add(|at| {
                let facts = [
                    ("Name", "First example"),
                    ("Address", "192.168.1.30"),
                    ("A longer name", SENTENCE),
                ];
                scene.facts(at, &facts)
            });
            flow.add(|at| {
                let tones = [
                    (Tone::Plain, "Plain"),
                    (Tone::Info, "New"),
                    (Tone::Success, "Running"),
                    (Tone::Warning, "Slow"),
                    (Tone::Danger, "Failed"),
                ];
                let mut row = Row::new(at, &[1; 4]);
                for (tone, text) in tones {
                    row.add(|at| scene.badge(at, tone, text));
                }
                row.height()
            });
            flow.height()
        });
        row.add(|at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.alert(at, Tone::Info, "", "Something you may want to know."));
            for (tone, title) in [
                (Tone::Success, "Everything is saved"),
                (Tone::Warning, "Little space is left"),
                (Tone::Danger, "The first example has failed"),
            ] {
                flow.add(|at| scene.alert(at, tone, title, "This says what to do now."));
            }
            flow.add(|at| scene.progress(at, "Copying", 0.62));
            flow.add(|at| {
                let button = Button::new(to.next(), "Add the first", Look::Outlined);
                let button = button.icon(Icon::Plus);
                let text = "Whatever you add is shown here.";
                scene.empty(at, "There is nothing yet", text, &[button])
            });
            flow.height()
        });
        row.height()
    });
    flow.apart(|at| {
        let mut row = Row::new(at, &[2, 3]);
        row.add(|at| scene.clock(at, "12:34", Align::Start));
        row.add(|at| {
            scene.card(at, "A card with bars", |scene, at| {
                let bars = [
                    ("First", 1250.0),
                    ("Second", 830.5),
                    ("Third with a long name", -310.0),
                    ("Fourth", 0.0),
                    ("Fifth", f64::NAN),
                ];
                scene.chart(at, &bars, " MB")
            })
        });
        row.height()
    });
    flow.height()
}

fn inputs(scene: &mut Scene, at: At, menu: Option<&mut Menu>) -> i32 {
    let mut to = Actions(0);
    let mut flow = Flow::new(at);
    flow.add(|at| scene.heading(at, 1, "Fields and choices"));
    flow.add(|at| {
        let mut row = Row::new(at, &[1, 1, 1]);
        row.add(|at| {
            let mut name = editor("Some text");
            scene.field(at, &field("Name", "", ""), &mut name, to.next())
        });
        row.add(|at| {
            let field = field("Address", "192.168.1.30", "");
            scene.field(at, &field, &mut editor(""), to.next())
        });
        row.add(|at| {
            let zones: Vec<String> = (1..=100).map(|index| format!("Choice {index}")).collect();
            let zones: Vec<&str> = zones.iter().map(String::as_str).collect();
            let action = to.next();
            let choices = Actions(1000).choices(&zones);
            scene.select(at, "One of many", &choices, Some(41), action, menu)
        });
        row.add(|at| {
            let field = field("With a mistake", "", "Write a number between 1 and 9.");
            scene.field(at, &field, &mut editor("twelve"), to.next())
        });
        row.add(|at| {
            let field = field("Cannot be changed", "", "");
            scene.field(at, &field, &mut editor("Fixed"), None)
        });
        row.add(|at| {
            let actions = NumberActions {
                less: to.next().unwrap_or(0),
                write: to.next().unwrap_or(0),
                more: to.next().unwrap_or(0),
            };
            let field = field("Number", "", "");
            scene.number(at, &field, &mut editor("100"), PERCENT, Some(actions))
        });
        row.height()
    });
    flow.add(|at| {
        let mut text = editor(&format!("{SENTENCE}\n\n{LONG}\nThe last line"));
        let field = field("More text", "", "");
        scene.long_field(at, &field, 4, &mut text, to.next())
    });
    flow.apart(|at| {
        let mut row = Row::new(at, &[1, 1, 1]);
        row.add(|at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.checkbox(at, "On", true, to.next()));
            flow.near(|at| scene.checkbox(at, "Off", false, to.next()));
            flow.near(|at| scene.checkbox(at, "On and fixed", true, None));
            flow.near(|at| scene.checkbox(at, SENTENCE, false, to.next()));
            flow.height()
        });
        row.add(|at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.switch(at, "On", true, to.next()));
            flow.near(|at| scene.switch(at, "Off", false, to.next()));
            flow.near(|at| scene.switch(at, "On and fixed", true, None));
            flow.near(|at| scene.switch(at, "Off and fixed", false, None));
            flow.height()
        });
        row.add(|at| {
            let mut choices = to.choices(&["First", "Second", "Third"]);
            choices.push(Choice::new("Not possible now", None));
            scene.radio(at, "One of a few", &choices, Some(1))
        });
        row.height()
    });
    flow.apart(|at| {
        let mut row = Row::new(at, &[1, 1, 1]);
        row.add(|at| scene.counter(at, "Counter", "3", to.next(), to.next()));
        row.add(|at| {
            let choices = to.choices(&["Day", "Week", "Month"]);
            scene.segments(at, "Very few choices", &choices, Some(1))
        });
        row.add(|at| {
            let action = to.next();
            scene.slider(at, "Brightness", 65.0, PERCENT, "65%", action)
        });
        row.height()
    });
    flow.apart(|at| {
        let looks = [
            ("Next step", Look::Strong, Icon::Check),
            ("Outlined", Look::Outlined, Icon::Search),
            ("Filled", Look::Filled, Icon::Clock),
            ("Quiet", Look::Quiet, Icon::Keyboard),
            ("Delete", Look::Danger, Icon::Trash),
        ];
        let mut buttons: Vec<Button<u32>> = looks
            .iter()
            .map(|&(label, look, _)| Button::new(to.next(), label, look))
            .collect();
        buttons.push(Button::new(None, "Not now", Look::Strong));
        for (label, look, icon) in looks {
            buttons.push(Button::new(to.next(), label, look).icon(icon));
        }
        buttons.push(Button::new(None, "Not now", Look::Outlined).icon(Icon::Disk));
        for icon in [Icon::Gear, Icon::Power, Icon::Close] {
            buttons.push(Button::new(to.next(), "", Look::Outlined).icon(icon));
        }
        scene.buttons(at, &buttons)
    });
    flow.height()
}

fn lists(scene: &mut Scene, at: At) -> i32 {
    let mut to = Actions(0);
    let mut flow = Flow::new(at);
    flow.add(|at| scene.heading(at, 1, "Lists and tables"));
    flow.near(|at| {
        let choices = to.choices(&["First part", "Second part", "Third part"]);
        scene.tabs(at, &choices, 1)
    });
    flow.add(|at| {
        let mut row = Row::new(at, &[1, 1]);
        row.add(|at| {
            let button = |action, label| Some(Button::new(action, label, Look::Outlined));
            let entries = [
                Entry {
                    title: "Chosen",
                    detail: "With a second line",
                    trailing: "1.2 GB",
                    is_selected: true,
                    action: to.next(),
                    ..Entry::default()
                },
                Entry {
                    title: "With a badge",
                    detail: "Something about it",
                    badge: Some((Tone::Success, "Running")),
                    action: to.next(),
                    ..Entry::default()
                },
                Entry {
                    title: "With a button",
                    detail: SENTENCE,
                    button: button(to.next(), "Remove"),
                    action: to.next(),
                    ..Entry::default()
                },
                Entry {
                    title: LONG,
                    trailing: "A long text at the end of it",
                    badge: Some((Tone::Warning, "Slow")),
                    ..Entry::default()
                },
                Entry {
                    title: "Only a title",
                    ..Entry::default()
                },
            ];
            scene.list(at, &entries)
        });
        row.add(|at| {
            let columns = [
                ("Name", Align::Start, 3),
                ("State", Align::Start, 2),
                ("Size", Align::End, 1),
            ];
            let columns = columns.map(|(title, align, weight)| Column {
                title,
                align,
                weight,
            });
            let rows = [
                ["First", "Running", "12"],
                ["Second with a name that is too long", "Failed", "3,400"],
                ["Παράδειγμα", "Stopped", "0"],
                [LONG, LONG, LONG],
            ];
            scene.table(at, &columns, &rows)
        });
        row.height()
    });
    flow.apart(|at| {
        scene.section(at, "An open section", true, to.next(), |scene, at| {
            scene.body(at, SENTENCE)
        })
    });
    flow.near(|at| scene.section(at, "A closed section", false, to.next(), |_, _| 0));
    flow.apart(|at| {
        let mut row = Row::new(at, &[1; 5]);
        for icon in Icon::ALL {
            row.add(|at| {
                scene.icon((at.x, at.y + 1), icon, TEXT);
                let name = format!("{icon:?}");
                scene.text((at.x + 30, at.y), SMALL, Face::Regular, MUTED, &name);
                26
            });
        }
        row.height()
    });
    flow.height()
}

fn dialog(scene: &mut Scene) {
    let mut scroll = Scroll::default();
    scene.dialog("Remove the first example?", &mut scroll, |scene, at| {
        let mut flow = Flow::new(at);
        flow.add(|at| scene.body(at, "It is gone for good. Nothing else changes."));
        flow.add(|at| {
            let buttons = [
                Button::new(Some(1), "Remove it", Look::Danger),
                Button::new(Some(2), "Cancel", Look::Outlined),
            ];
            scene.buttons(at, &buttons)
        });
        flow.height()
    });
}

fn path(outline: Outline, fill: Option<u32>, line: Option<(u32, f32)>) -> Shape {
    let outline = Rc::new(outline);
    Shape::Path {
        outline,
        fill,
        line,
    }
}

fn write(scene: &mut Scene, at: Point, face: Face, size: u16, color: u32, text: &str) {
    let style = Style { face, size };
    let shape = scene.fonts.line(at, Align::Center, style, color, text);
    scene.draw(shape);
}

const HEART: &str = "M50 88C20 62 8 48 8 32A21 21 0 0 1 50 28 21 21 0 0 1 92 32C92 48 80 62 50 88z";

/// Each in a field of 100 by 100.
fn shapes() -> Vec<(&'static str, Vec<Shape>)> {
    let star: Vec<Point> = (0..10)
        .map(|index| {
            let angle = index as f32 * std::f32::consts::PI / 5.0;
            let radius = if index % 2 == 0 { 44.0 } else { 18.0 };
            (50.0 + radius * angle.sin(), 52.0 - radius * angle.cos())
        })
        .collect();
    let read = |data| Outline::path(data).expect("a path");
    let circle = |x, y| Outline::circle((x, y), 26.0);
    let half = |color| Some(0x70 << 24 | color);
    let rect = Rect::new(18, 24, 64, 48);
    let shadow = |blur| Shape::Shadow {
        rect: Rect::new(rect.x, rect.y + blur / 3, rect.width, rect.height),
        radius: 8,
        blur,
        color: 0x50 << 24,
    };
    let sheet = Outline::rect((18.0, 24.0), 64.0, 48.0, 8.0);
    vec![
        (
            "Box",
            vec![path(
                Outline::rect((8.0, 18.0), 84.0, 64.0, 14.0),
                Some(RAISED),
                Some((LIVING, 2.5)),
            )],
        ),
        (
            "Ellipse",
            vec![path(
                Outline::ellipse((50.0, 50.0), 44.0, 28.0),
                Some(BLUE),
                None,
            )],
        ),
        (
            "Polygon",
            vec![path(Outline::polygon(&star), Some(AMBER), None)],
        ),
        (
            "Heart",
            vec![path(read(HEART), Some(RED), Some((TEXT, 3.0)))],
        ),
        (
            "Hole",
            vec![path(
                read(
                    "M50 6A44 44 0 1 1 50 94 44 44 0 1 1 50 6zM50 28A22 22 0 1 0 50 72 22 22 0 1 0 50 28z",
                ),
                Some(LIVING),
                None,
            )],
        ),
        (
            "Part of a circle",
            vec![
                path(read("M50 50V8A42 42 0 1 1 13.6 71z"), Some(PINK), None),
                path(read("M44 46L8 66A42 42 0 0 1 44 4z"), Some(EDGE), None),
            ],
        ),
        (
            "Lines",
            [0.5, 1.0, 2.0, 4.0, 8.0]
                .iter()
                .zip(0u8..)
                .map(|(width, index)| {
                    let y = 14.0 + f32::from(index) * 15.0;
                    let line = Outline::line((10.0, y + 12.0), (90.0, y));
                    path(line, None, Some((TEXT, *width)))
                })
                .collect(),
        ),
        (
            "Curve",
            vec![
                path(
                    read("M6 78C22 78 24 30 40 30S56 60 68 52 82 16 94 16V90H6z"),
                    half(BLUE),
                    None,
                ),
                path(
                    read("M6 78C22 78 24 30 40 30S56 60 68 52 82 16 94 16"),
                    None,
                    Some((BLUE, 3.0)),
                ),
            ],
        ),
        (
            "Transparent",
            vec![
                path(circle(38.0, 38.0), half(RED), None),
                path(circle(62.0, 38.0), half(AMBER), None),
                path(circle(50.0, 60.0), half(BLUE), None),
            ],
        ),
        (
            "Small shadow",
            vec![shadow(6), path(sheet.clone(), Some(TEXT), None)],
        ),
        (
            "Large shadow",
            vec![shadow(24), path(sheet, Some(TEXT), None)],
        ),
    ]
}

fn moved(shape: Shape, x: i32, y: i32) -> Shape {
    match shape {
        Shape::Path {
            outline,
            fill,
            line,
        } => {
            let outline = Rc::unwrap_or_clone(outline).moved((x as f32, y as f32));
            path(outline, fill, line)
        }
        Shape::Shadow {
            rect,
            radius,
            blur,
            color,
        } => Shape::Shadow {
            rect: Rect::new(rect.x + x, rect.y + y, rect.width, rect.height),
            radius,
            blur,
            color,
        },
        other => other,
    }
}

fn drawing(scene: &mut Scene, at: At) -> i32 {
    let mut flow = Flow::new(at);
    flow.add(|at| scene.heading(at, 1, "Free shapes and symbols"));
    flow.add(|at| {
        // Shadows need a lighter ground to be seen.
        let columns = (at.width / 120).max(1);
        let all = shapes();
        let rows = (all.len() as i32 + columns - 1) / columns;
        scene.fill(Rect::new(at.x, at.y, at.width, rows * 136), 16, 0x3A_5F59);
        for ((name, shapes), index) in all.into_iter().zip(0..) {
            let x = at.x + index % columns * at.width / columns + (at.width / columns - 100) / 2;
            let y = at.y + index / columns * 136 + 4;
            for shape in shapes {
                scene.draw(moved(shape, x, y));
            }
            let place = (x as f32 + 50.0, y as f32 + 114.0);
            write(scene, place, Face::Regular, 14, TEXT, name);
        }
        rows * 136
    });
    flow.add(|at| {
        let mut row = Row::new(at, &[2, 2, 1]);
        row.add(|at| {
            let symbols = "♠ ♥ ♦ ♣  ♔ ♕ ♖ ♗ ♘ ♙ ♚ ♛ ♜ ♝ ♞ ♟  ⚀ ⚁ ⚂ ⚃ ⚄ ⚅\n\
← ↑ → ↓ ↔ ↕ ↖ ↗ ↘ ↙ ↺ ↻ ⇐ ⇒ ⇄  ★ ☆ ✓ ✗ ✔ ✖\n\
■ □ ▲ △ ▶ ▼ ◀ ◆ ◇ ○ ● ◐ ◑  ⚐ ⚑ ☀ ☁ ☂ ☃ ☾ ♪ ♫\n\
😀 😂 😍 😎 🤔 😢 😡 👍 👎 👏 🙏 ❤ 💔 🔥 ⭐ ✅ ❌ ⚠\n\
🎮 🎲 🎯 🏆 🏁 🎁 🎂 🎵 🐍 🐱 🐶 🐟 🍎 🍒 🍕 🌍 🌙 🌧\n\
🔍 🔑 🔒 📅 📌 📎 📈 📦 💡 💣 💎 💰 🚗 🚀 🚲 🏠 ⏱ ⚙";
            scene.body(at, symbols)
        });
        row.add(|at| {
            let mut flow = Flow::new(at);
            for text in ["♠♥♦♣♚♛♜", "🐍🍎💣🚩🏆", "←↺→✓✗★"] {
                flow.near(|at| {
                    let place = (at.x + at.width / 2) as f32;
                    let place = (place, (at.y + 24) as f32);
                    write(scene, place, Face::Bold, 40, TEXT, text);
                    48
                });
            }
            flow.height()
        });
        row.add(|at| {
            let lines = ["┌──┬──┐", "│♠ │ 7│", "├──┼──┤", "│░▒│▓█│", "└──┴──┘"];
            for (line, index) in lines.iter().zip(0..) {
                let place = (at.x, at.y + index * SMALL.1);
                scene.text(place, SMALL, Face::Mono, TEXT, line);
            }
            5 * SMALL.1
        });
        row.height()
    });
    flow.add(|at| {
        let y = at.y as f32 + 60.0;
        let mut x = at.x as f32;
        let middle = Outline::line((x, y), (x + at.width as f32, y));
        scene.draw(path(middle, None, Some((LINE, 1.0))));
        for size in [11, 16, 24, 40, 80] {
            let style = |face| Style { face, size };
            for face in [Face::Regular, Face::Bold] {
                let text = "H5♥";
                let shape = scene
                    .fonts
                    .line((x, y), Align::Start, style(face), TEXT, text);
                scene.draw(shape);
                x += scene.fonts.width(style(face), text) + 10.0;
            }
        }
        120
    });
    flow.height()
}

const CARD: (i32, i32) = (92, 128);

fn card(scene: &mut Scene, (x, y): (i32, i32), rank: usize, suit: usize, is_lifted: bool) {
    const RANKS: [&str; 13] = [
        "A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K",
    ];
    /// Where the signs are, in columns and in 24 rows.
    const SIGNS: [&[(i32, i32)]; 10] = [
        &[(0, 12)],
        &[(0, 3), (0, 21)],
        &[(0, 3), (0, 12), (0, 21)],
        &[(-1, 3), (1, 3), (-1, 21), (1, 21)],
        &[(-1, 3), (1, 3), (0, 12), (-1, 21), (1, 21)],
        &[(-1, 3), (1, 3), (-1, 12), (1, 12), (-1, 21), (1, 21)],
        &[
            (-1, 3),
            (1, 3),
            (0, 7),
            (-1, 12),
            (1, 12),
            (-1, 21),
            (1, 21),
        ],
        &[
            (-1, 3),
            (1, 3),
            (0, 7),
            (-1, 12),
            (1, 12),
            (0, 17),
            (-1, 21),
            (1, 21),
        ],
        &[
            (-1, 3),
            (1, 3),
            (-1, 9),
            (1, 9),
            (0, 12),
            (-1, 15),
            (1, 15),
            (-1, 21),
            (1, 21),
        ],
        &[
            (-1, 3),
            (1, 3),
            (0, 6),
            (-1, 9),
            (1, 9),
            (-1, 15),
            (1, 15),
            (0, 18),
            (-1, 21),
            (1, 21),
        ],
    ];
    let blur = if is_lifted { 22 } else { 4 };
    let (width, height) = CARD;
    scene.draw(Shape::Shadow {
        rect: Rect::new(x, y + blur / 2, width, height),
        radius: 8,
        blur,
        color: 0x68 << 24,
    });
    let sheet = Outline::rect((x as f32, y as f32), width as f32, height as f32, 8.0);
    scene.draw(path(sheet, Some(0xFB_FAF4), Some((0xB0_B4AA, 1.0))));
    let sign = ["♠", "♥", "♣", "♦"][suit];
    let color = if suit.is_multiple_of(2) {
        0x1A_2322
    } else {
        0xC8_2F3D
    };
    let corner = |y: i32| (x as f32 + 13.0, y as f32);
    write(scene, corner(y + 15), Face::Bold, 18, color, RANKS[rank]);
    write(scene, corner(y + 32), Face::Regular, 15, color, sign);
    let center = (x + width / 2 + 9, y + height / 2);
    if let Some(signs) = SIGNS.get(rank) {
        let size = if rank == 0 { 52 } else { 23 };
        for (column, row) in *signs {
            let place = (center.0 + column * 18, y + row * height / 24);
            let place = (place.0 as f32, place.1 as f32);
            write(scene, place, Face::Regular, size, color, sign);
        }
    } else {
        let figure = ["♞", "♛", "♚"][rank - 10];
        let place = (center.0 as f32, center.1 as f32);
        write(scene, place, Face::Regular, 60, color, figure);
    }
}

/// All cards and 200 more shapes. One card follows the pointer.
fn board(scene: &mut Scene, whole: Rect, pointer: (i32, i32)) {
    scene.fill(whole, 0, 0x1E_5B4B);
    for index in 0..200 {
        let place = (index % 25 * 76 + 40, 660 + index / 25 * 50);
        let (x, y) = (place.0 as f32, place.1 as f32);
        let color = [AMBER, BLUE, LIVING, PINK][index as usize % 4];
        let shape = match index % 3 {
            0 => path(
                Outline::circle((x, y), 19.0),
                Some(color),
                Some((GROUND, 2.0)),
            ),
            1 => {
                let heart = Outline::path(HEART).expect("a heart").scaled(0.42);
                path(heart.moved((x - 21.0, y - 21.0)), Some(color), None)
            }
            _ => path(
                Outline::rect((x - 18.0, y - 18.0), 36.0, 36.0, 7.0),
                Some(0x60 << 24 | color),
                Some((color, 2.5)),
            ),
        };
        scene.draw(shape);
    }
    for index in 0..51 {
        let place = (30 + index % 17 * 110, 30 + index / 17 * 150);
        let index = index as usize;
        card(scene, place, index % 13, index / 13, false);
    }
    card(scene, pointer, 12, 3, true);
}

/// Other programs on the PC only make it slower.
fn fastest(mut run: impl FnMut()) -> Duration {
    let times = (0..20).map(|_| {
        let start = Instant::now();
        run();
        start.elapsed()
    });
    times.min().unwrap_or_default()
}

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder"));
    std::fs::create_dir_all(&folder).expect("the folder");
    let start = Instant::now();
    let mut fonts = Fonts::new();
    println!("fonts: read in {:?}", start.elapsed());
    for (name, size, text) in [("symbols", 17, "♠"), ("large letters", 60, "A")] {
        let face = Face::Regular;
        let start = Instant::now();
        fonts.width(Style { face, size }, text);
        println!("{name}: read in {:?}", start.elapsed());
    }
    for (width, height) in [(1920, 1080), (1024, 768), (480, 800)] {
        let whole = Rect::new(0, 0, width, height);
        for name in [
            "texts", "inputs", "lists", "select", "dialog", "end", "focus", "drawing", "board",
        ] {
            let draw = |fonts: &mut Fonts, pointer| {
                let mut scene = Scene::new(fonts, whole);
                scene.fill(whole, 0, GROUND);
                let mut scroll = Scroll::default();
                let mut menu = Menu::new(Some(41));
                menu.edit(Edit::Up, &Actions(0).choices(&["Any"; 100]));
                if name == "focus" {
                    (scene.focus, scene.hover) = (Some(2), Some(1));
                }
                if name == "end" {
                    scroll.top = 100_000;
                }
                scene.scroll(whole, WIDTH, &mut scroll, |scene, at| match name {
                    "texts" | "dialog" => texts(scene, at),
                    "lists" => lists(scene, at),
                    "drawing" => drawing(scene, at),
                    "board" => 0,
                    "select" => inputs(scene, at, Some(&mut menu)),
                    _ => inputs(scene, at, None),
                });
                match name {
                    "board" => board(&mut scene, whole, pointer),
                    "dialog" => dialog(&mut scene),
                    "end" => scene.toast(Tone::Success, "The first example is saved.", Some(9999)),
                    _ => {}
                }
                scene.finish()
            };
            let pointer = (width / 3, height / 2);
            let Drawn { items, .. } = draw(&mut fonts, pointer);
            let arranged = fastest(|| drop(draw(&mut fonts, pointer)));
            let mut picture = Picture::new(width, height);
            let painted = fastest(|| picture.paint(&items, whole, &mut fonts));
            println!("{name} {width}x{height}: arranged in {arranged:?}, painted in {painted:?}");
            if name == "board" {
                let next = draw(&mut fonts, (pointer.0 + 9, pointer.1 + 6)).items;
                let area = damage(&items, &next);
                let moved = fastest(|| picture.paint(&next, area, &mut fonts));
                println!("{name} {width}x{height}: moved in {moved:?}");
            }
            let mut data = format!("P6 {width} {height} 255\n").into_bytes();
            for pixel in picture.pixels {
                data.extend_from_slice(&pixel.to_be_bytes()[1..]);
            }
            let file = folder.join(format!("{name}-{width}.ppm"));
            std::fs::write(file, data).expect("the picture");
        }
    }
}
