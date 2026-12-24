//! Writes pictures of all elements, to check their look without starting EvolOS:
//! `cargo run -p evolos-elements --example gallery --target <your PC> -- <folder>`

use std::{path::PathBuf, time::Instant};

use evolos_elements::{
    content::{Align, Tone},
    editor::{Edit, Editor},
    field::{Field, Limits, NumberActions},
    flow::{At, Flow, Row, Scroll},
    font::{Face, Fonts},
    icon::Icon,
    list::{Column, Entry},
    paint::{Picture, Rect},
    scene::{Button, Drawn, Look, Scene as AnyScene},
    select::{Choice, Menu},
    style::{GROUND, MUTED, SMALL, TEXT},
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

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder"));
    std::fs::create_dir_all(&folder).expect("the folder");
    let mut fonts = Fonts::new();
    for (width, height) in [(1920, 1080), (1024, 768), (480, 800)] {
        let whole = Rect::new(0, 0, width, height);
        for name in [
            "texts", "inputs", "lists", "select", "dialog", "end", "focus",
        ] {
            let mut draw = || {
                let mut scene = Scene::new(&mut fonts, whole);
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
                    "select" => inputs(scene, at, Some(&mut menu)),
                    _ => inputs(scene, at, None),
                });
                match name {
                    "dialog" => dialog(&mut scene),
                    "end" => scene.toast(Tone::Success, "The first example is saved.", Some(9999)),
                    _ => {}
                }
                scene.finish()
            };
            draw();
            let start = Instant::now();
            let Drawn { items, .. } = draw();
            let arranged = start.elapsed();
            let mut picture = Picture::new(width, height);
            picture.paint(&items, whole, &mut fonts);
            let start = Instant::now();
            picture.paint(&items, whole, &mut fonts);
            let painted = start.elapsed();
            println!("{name} {width}x{height}: arranged in {arranged:?}, painted in {painted:?}");
            let mut data = format!("P6 {width} {height} 255\n").into_bytes();
            for pixel in picture.pixels {
                data.extend_from_slice(&pixel.to_be_bytes()[1..]);
            }
            let file = folder.join(format!("{name}-{width}.ppm"));
            std::fs::write(file, data).expect("the picture");
        }
    }
}
