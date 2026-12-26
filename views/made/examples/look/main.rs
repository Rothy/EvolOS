//! Opens a view in parts, uses it and draws pictures of it:
//!
//! `cargo run --example look -p evolos-made --target x86_64-pc-windows-gnu -- FOLDER FILE STEP...`
//!
//! The steps, one after the other, at first with a window of 1366x768:
//!
//! - `size:800,600` another size of the window
//! - `press:X,Y` and `move:X,Y`
//! - `drag:X,Y,X,Y` from one place to another, `hold:X,Y,X,Y` without letting go
//! - `key:tab` or `key:shift+tab`, and any other key with a name
//! - `type:Text`
//! - `wait:1.5` seconds
//! - `picture:NAME`
//! - `measure` how long a picture takes while time goes on and the pointer
//!   moves, with a thing in the hand after `hold`
//!
//! Without steps, there is one picture. The program says what is wrong in the
//! view, what happened while it ran, and its values at the end.

mod png;

use std::{fs, path::Path, time::Instant};

use evolos_elements::{
    editor::Edit,
    font::Fonts,
    paint::{Picture, damage},
};
use evolos_made::{Live, Screen};
use evolos_protocol::{Key, keys};
use evolos_view_parts::{Parts, check};

/// 24 December 2026, 15:04.
const NOW: f64 = 1_798_124_640.0;
/// What a restless hand does while it drags.
const STEPS: i32 = 8;

struct Desk {
    screen: Screen,
    fonts: Fonts,
    now: f64,
    size: (i32, i32),
    /// Where the pointer is, and whether its button is pressed.
    pointer: ((i32, i32), bool),
}

impl Desk {
    fn draw(&mut self) -> Picture {
        let mut picture = Picture::new(self.size.0, self.size.1);
        let area = picture.whole();
        let items = self.screen.view(&mut self.fonts, area);
        picture.paint(&items, area, &mut self.fonts);
        picture
    }

    fn wait(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end {
            let rest = self.screen.rest().unwrap_or(seconds).max(1.0 / 60.0);
            self.now = (self.now + rest).min(end);
            self.screen.tick(self.now);
            self.draw();
        }
    }

    fn point(&mut self, place: (i32, i32), button: bool) {
        self.screen.tick(self.now);
        self.screen.point(&mut self.fonts, place, button);
        self.pointer = (place, button);
        self.draw();
    }

    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) {
        self.point(from, false);
        for step in 0..=STEPS {
            let at = |from: i32, to: i32| from + (to - from) * step / STEPS;
            self.point((at(from.0, to.0), at(from.1, to.1)), true);
        }
    }

    fn key(&mut self, name: &str) {
        let (shift, name) = match name.strip_prefix("shift+") {
            Some(name) => (true, name),
            None => (false, name),
        };
        let (usage, edit) = match name {
            "tab" => (keys::TAB, None),
            "enter" => (keys::ENTER, None),
            "escape" => (keys::ESCAPE, None),
            "space" => (keys::SPACE, Some(Edit::Insert(' '))),
            "left" => (keys::LEFT, Some(Edit::Left { word: false })),
            "right" => (keys::RIGHT, Some(Edit::Right { word: false })),
            "up" => (keys::UP, Some(Edit::Up)),
            "down" => (keys::DOWN, Some(Edit::Down)),
            "backspace" => (keys::BACKSPACE, Some(Edit::Backspace { word: false })),
            name => (0, name.chars().next().map(Edit::Insert)),
        };
        let key = Key {
            usage,
            shift,
            ..Key::default()
        };
        self.screen.tick(self.now);
        if !self.screen.key(&mut self.fonts, key, edit) && usage == keys::TAB {
            self.screen.step(!shift);
        }
        self.draw();
    }

    fn measure(&mut self) {
        let mut picture = Picture::new(self.size.0, self.size.1);
        let area = picture.whole();
        let (mut views, mut changes, mut wholes) = (Vec::new(), Vec::new(), Vec::new());
        let mut before = Vec::new();
        let ((x, y), button) = self.pointer;
        for turn in 0..60 {
            let begin = Instant::now();
            // A change of the time makes everything new.
            self.screen.tick(self.now + f64::from(turn));
            let place = (x + turn % 9 * 5, y + turn % 7 * 5);
            self.screen.point(&mut self.fonts, place, button);
            let items = self.screen.view(&mut self.fonts, area);
            views.push(begin.elapsed());
            picture.paint(&items, damage(&before, &items), &mut self.fonts);
            changes.push(begin.elapsed());
            let begin = Instant::now();
            picture.paint(&items, area, &mut self.fonts);
            wholes.push(begin.elapsed());
            before = items;
        }
        let kinds = [
            ("evaluate and arrange", views),
            ("the same and paint what changed", changes),
            ("paint everything", wholes),
        ];
        for (what, mut times) in kinds {
            times.sort_unstable();
            println!("{what}: {:?} usually, {:?} at most", times[30], times[59]);
        }
    }
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let folder = arguments.next().expect("a folder for the pictures");
    let file = arguments.next().expect("a file with parts");
    let name = Path::new(&file).file_stem().expect("a file");
    let name = name.to_string_lossy().into_owned();
    let text = fs::read_to_string(&file).expect("the file");
    let checked = Parts::read(&text).map_err(|problem| Vec::from([problem]));
    let checked = match checked.and_then(|parts| check(&parts)) {
        Ok(checked) => checked,
        Err(problems) => {
            for problem in problems {
                println!("{name}: {problem}");
            }
            std::process::exit(1);
        }
    };
    let begin = Instant::now();
    let trial = Live::trial(&checked);
    println!("{name}: tried in {:?}", begin.elapsed());
    for problem in trial.err().into_iter().flatten() {
        println!("{name}: {problem}");
    }

    let mut desk = Desk {
        screen: Screen::parts(Live::new(checked, NOW, 1)),
        fonts: Fonts::new(),
        now: NOW,
        size: (1366, 768),
        pointer: ((0, 0), false),
    };
    desk.screen.tick(NOW);
    desk.draw();
    let mut steps: Vec<String> = arguments.collect();
    if steps.is_empty() {
        steps.push("picture:first".into());
    }
    for step in &steps {
        let (kind, value) = step.split_once(':').unwrap_or((step, ""));
        let numbers: Vec<i32> = value.split(',').flat_map(str::parse).collect();
        match (kind, numbers.as_slice()) {
            ("size", &[width, height]) => desk.size = (width, height),
            ("press", &[x, y]) => {
                desk.point((x, y), false);
                desk.point((x, y), true);
                desk.point((x, y), false);
            }
            ("move", &[x, y]) => desk.point((x, y), false),
            ("hold", &[x, y, to_x, to_y]) => desk.drag((x, y), (to_x, to_y)),
            ("drag", &[x, y, to_x, to_y]) => {
                desk.drag((x, y), (to_x, to_y));
                desk.point((to_x, to_y), false);
            }
            ("key", _) => desk.key(value),
            ("type", _) => value.chars().for_each(|letter| {
                desk.key(letter.encode_utf8(&mut [0; 4]));
            }),
            ("wait", _) => desk.wait(value.parse().expect("seconds")),
            ("picture", _) => {
                let picture = desk.draw();
                let target = Path::new(&folder).join(format!("{name}-{value}.png"));
                fs::write(target, png::write(&picture)).expect("the picture");
            }
            ("measure", _) => desk.measure(),
            _ => panic!("no such step: {step}"),
        }
        if let Some(problem) = desk.screen.problem() {
            println!("{name}: after {step}: {problem}");
        }
    }
    println!("{}", desk.screen.values_as_json());
}
