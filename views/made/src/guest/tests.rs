use super::*;
use evolos_protocol::{Key, keys};

const VIEW: &str = r#"{"title":"Thing","values":{"a":1},"content":[
{"button":"More","do":"a = a + 1"},{"text":"= {a}"}]}"#;
const COUNTS: &str = r#"{"title":"Count","values":{"a":0},"every second":"a = a + 1",
"content":[{"text":"= {a}"}]}"#;
const BOXES: &str = r##"=== view
{"title":"Boxes","values":{"a":1},"content":[
{"row":[{"button":"More","do":"more()"},{"text":"= {a}"}]},
{"board":[400,300],"content":[{"element":"box","at":[10,10]}]}]}
=== element box
{"size":[80,80],"content":[{"rect":[0,0,80,80],"fill":"#cc3333"}]}
=== processes
// Adds one.
function more() {
  a += 1;
  if (a === 3) a = null.length;
}
"##;
const BALL: &str = r#"=== view
{"title":"Ball","values":{"x":0,"runs":false},"every":[{"seconds":0.03,"if":"runs","do":"x = (x + 1) % 300"}],"content":[
{"button":"Go","do":"runs = !runs"},
{"board":[400,300],"content":[{"circle":["x",50,20],"fill":"red"}]}]}
"#;
const WIDTH: u32 = 640;
const HEIGHT: u32 = 480;

/// A cell and the program with the window.
struct Pair {
    guest: Guest,
    memory: Vec<u32>,
    now: Duration,
    description: String,
    said: Vec<FromView>,
}

impl Pair {
    fn new(description: &str) -> Pair {
        let mut pair = Pair {
            guest: Guest::default(),
            memory: vec![0; (WIDTH * HEIGHT) as usize],
            now: Duration::from_secs(5),
            description: description.into(),
            said: Vec::new(),
        };
        pair.tell(ToView::Size {
            width: WIDTH,
            height: HEIGHT,
        });
        pair.open();
        pair
    }

    fn open(&mut self) {
        self.tell(ToView::Open {
            address: String::new(),
            scripts: false,
        });
        self.go();
    }

    fn tell(&mut self, event: ToView) {
        self.guest.take(event, self.now);
    }

    /// Answers and shows until nothing is left to say.
    fn go(&mut self) {
        loop {
            self.guest.draw(&mut self.memory, self.now);
            let Some(message) = self.guest.next_message() else {
                break;
            };
            match &message {
                FromView::Load { id, .. } => {
                    let id = *id;
                    for piece in self.description.clone().as_bytes().chunks(MAX_TEXT) {
                        let data = piece.to_vec();
                        self.tell(ToView::Data { id, data });
                    }
                    self.tell(ToView::Done { id });
                }
                FromView::Drawn { .. } => self.tell(ToView::Shown),
                _ => {}
            }
            self.said.push(message);
        }
    }

    fn press(&mut self, usage: u8) {
        self.tell(ToView::Key {
            key: Key {
                usage,
                ..Key::default()
            },
            letter: None,
        });
        self.go();
    }

    fn after(&mut self, milliseconds: u64) {
        self.now += Duration::from_millis(milliseconds);
        self.go();
    }

    /// How many pictures came since the last question.
    fn drawn(&mut self) -> usize {
        let said = core::mem::take(&mut self.said);
        let drawn = |message: &&FromView| matches!(message, FromView::Drawn { .. });
        said.iter().filter(drawn).count()
    }

    fn values(&mut self) -> String {
        let said = core::mem::take(&mut self.said).into_iter();
        let texts = said.filter_map(|message| match message {
            FromView::Values { text, .. } => Some(text),
            _ => None,
        });
        texts.collect()
    }

    fn words(&mut self) -> String {
        self.said.clear();
        self.tell(ToView::Read);
        self.go();
        let texts = self.said.iter().filter_map(|message| match message {
            FromView::Text(text) => Some(text.as_str()),
            _ => None,
        });
        assert_eq!(self.said.last(), Some(&FromView::WasRead));
        texts.collect()
    }

    fn uses(&mut self, name: &str) -> (bool, String) {
        self.uses_with(name, None)
    }

    fn uses_with(&mut self, name: &str, value: Option<&str>) -> (bool, String) {
        self.said.clear();
        for piece in parts(value.unwrap_or_default()) {
            self.tell(ToView::Value(piece.into()));
        }
        self.tell(ToView::Use {
            name: name.into(),
            has_value: value.is_some(),
        });
        self.go();
        let used = self.said.iter().find_map(|message| match message {
            FromView::Used { is_done, text } => Some((*is_done, text.clone())),
            _ => None,
        });
        used.expect("an answer")
    }

    fn has(&self, color: u32) -> bool {
        self.memory.contains(&color)
    }
}

#[test]
fn it_asks_for_its_description_and_draws_it() {
    let mut pair = Pair::new(VIEW);
    assert_eq!(pair.said[0], FromView::Engine(ENGINE.into()));
    assert!(matches!(&pair.said[1], FromView::Load { id: 1, address } if address.is_empty()));
    assert!(pair.has(GROUND) && !pair.has(0));
    assert_eq!(pair.drawn(), 1);
    assert_eq!(pair.guest.rest(pair.now), None, "nothing would change");
    assert!(pair.words().contains("= 1"));
}

#[test]
fn keys_reach_it_and_only_what_changed_is_drawn_again() {
    let mut pair = Pair::new(VIEW);
    pair.said.clear();
    pair.press(keys::ENTER);
    let part = pair.said.iter().find_map(|message| match message {
        FromView::Drawn { area, .. } => Some(*area),
        _ => None,
    });
    let part = part.expect("the number is new");
    assert!(part.width * part.height < WIDTH * HEIGHT / 4, "{part:?}");
    let drawn = pair.memory.clone();
    pair.tell(ToView::Size {
        width: WIDTH,
        height: HEIGHT,
    });
    pair.memory.fill(0);
    pair.go();
    assert!(drawn == pair.memory, "a part looks like the whole");
    assert!(pair.words().contains("= 2"));
    pair.press(keys::ESCAPE);
    let is_unused =
        |message: &FromView| matches!(message, FromView::Unused(key) if key.usage == keys::ESCAPE);
    assert!(pair.said.iter().any(is_unused));
}

#[test]
fn it_writes_nothing_while_the_picture_is_on_its_way() {
    let mut pair = Pair::new(VIEW);
    let before = pair.memory.clone();
    pair.guest.is_busy = true;
    pair.press(keys::ENTER);
    assert!(pair.memory == before);
    pair.tell(ToView::Shown);
    pair.go();
    assert!(pair.memory != before);
    let before = pair.memory.clone();
    pair.tell(ToView::Visible(false));
    pair.press(keys::ENTER);
    assert!(pair.memory == before && pair.words().contains("= 3"));
}

#[test]
fn values_are_told_at_most_every_second() {
    let mut pair = Pair::new(VIEW);
    pair.after(5000);
    assert_eq!(pair.values(), "");
    pair.press(keys::ENTER);
    pair.press(keys::ENTER);
    let first = pair.values();
    assert!(first.contains(r#""a":2"#), "{first}");
    assert!(pair.guest.rest(pair.now).unwrap() <= SECOND);
    pair.after(1000);
    let next = pair.values();
    assert!(check(&next).is_ok() && next.contains(r#""a":3"#), "{next}");
    assert_eq!(pair.guest.rest(pair.now), None);
}

#[test]
fn elements_are_used_by_their_names() {
    let mut pair = Pair::new(VIEW);
    assert!(pair.uses("More").0);
    let (is_done, problem) = pair.uses("Less");
    assert!(!is_done && problem.contains("Less"), "{problem}");
    assert!(pair.words().contains("= 2"));
    let field = r#"{"title":"Note","values":{"a":""},"content":[
        {"input":"a","label":"Text","lines":5}]}"#;
    let mut pair = Pair::new(field);
    let long = "word ".repeat(400);
    let (is_done, text) = pair.uses_with("Text", Some(&long));
    assert!(is_done, "{text}");
    assert!(pair.values().contains(long.trim()));
}

#[test]
fn values_go_out_at_once_when_the_person_leaves() {
    let mut pair = Pair::new(VIEW);
    pair.press(keys::ENTER);
    assert_ne!(pair.values(), "");
    pair.press(keys::ENTER);
    assert_eq!(pair.values(), "");
    pair.tell(ToView::Leave);
    pair.go();
    assert!(pair.values().contains(r#""a":3"#));
}

#[test]
fn a_new_version_goes_on_and_problems_are_told() {
    let mut pair = Pair::new(BOXES);
    pair.uses("More");
    pair.description = BOXES.replace("#cc3333", "#3333cc");
    pair.open();
    assert!(pair.words().contains("= 2"));
    assert!(pair.has(0x33_33cc) && !pair.has(0xcc_3333));
    pair.uses("More");
    let is_problem =
        |message: &FromView| matches!(message, FromView::Problem(text) if !text.is_empty());
    assert!(pair.said.iter().any(is_problem), "{:?}", pair.said);
}

#[test]
fn own_elements_are_shown_alone() {
    let mut pair = Pair::new(BOXES);
    pair.said.clear();
    pair.tell(ToView::Parts {
        names: vec!["box".into(), "ghost".into()],
        height: 100,
        ground: 0x12_3456,
    });
    pair.go();
    let part = |name: &str| {
        pair.said.iter().find_map(|message| match message {
            FromView::Part {
                name: of, height, ..
            } if of == name => Some(*height),
            _ => None,
        })
    };
    assert!(part("box").is_some_and(|height| (1..=100).contains(&height)));
    assert_eq!(part("ghost"), Some(0));
    assert!(pair.has(0x12_3456) && pair.has(0xcc_3333) && !pair.has(GROUND));
    pair.tell(ToView::Parts {
        names: Vec::new(),
        height: 0,
        ground: 0,
    });
    pair.go();
    assert!(pair.has(GROUND) && !pair.has(0x12_3456));
}

#[test]
fn only_what_moves_and_is_seen_wakes_it_often() {
    let often = PICTURE * 4;
    let mut pair = Pair::new(BALL);
    assert!(pair.guest.rest(pair.now).is_none_or(|rest| rest > often));
    pair.uses("Go");
    let rest = pair.guest.rest(pair.now).unwrap();
    assert!(rest <= often && rest >= PICTURE, "{rest:?}");
    pair.drawn();
    for _ in 0..10 {
        pair.after(40);
    }
    assert!(pair.drawn() >= 5);
    pair.tell(ToView::Visible(false));
    pair.after(1000);
    assert!(pair.guest.rest(pair.now).unwrap() > often, "nobody sees it");
    assert_eq!(pair.drawn(), 0);
}

#[test]
fn seconds_follow_the_clock_on_the_wall() {
    let mut pair = Pair::new(COUNTS);
    assert_eq!(pair.guest.rest(pair.now), Some(SECOND));
    for milliseconds in [1000, 1000, 400] {
        pair.after(milliseconds);
    }
    assert!(pair.words().contains("= 2"));
    let rest = pair.guest.due().unwrap() - pair.now;
    assert_eq!(rest, Duration::from_millis(600));
    pair.tell(ToView::Visible(false));
    pair.after(1000);
    assert!(pair.words().contains("= 3"), "it counts while nobody looks");
    pair.tell(ToView::Started(1_798_124_670_000));
    pair.after(1000);
    assert!(pair.guest.seconds(pair.now) > 1.7e9);
}

#[test]
fn what_makes_no_sense_changes_nothing() {
    let mut pair = Pair::new(BOXES);
    pair.said.clear();
    pair.description = "{".into();
    pair.open();
    let problem = FromView::Problem("This view cannot be shown.".into());
    assert!(pair.said.contains(&problem));
    assert!(pair.has(0xcc_3333), "the old one is still there");
    let size = |width, height| ToView::Size { width, height };
    for event in [
        ToView::Data {
            id: 77,
            data: vec![0xFF; 3],
        },
        ToView::Done { id: 77 },
        ToView::Failed { id: 77 },
        ToView::Pointer {
            x: i32::MIN,
            y: i32::MAX,
            pressed: true,
        },
        ToView::Wheel(i32::MIN),
        ToView::Wheel(i32::MAX),
        ToView::Started(u64::MAX),
        size(u32::MAX, u32::MAX),
        size(0, 0),
        size(1, 1),
    ] {
        pair.tell(event);
        pair.go();
    }
    pair.tell(ToView::Check(4));
    pair.go();
    assert_eq!(pair.said.last(), Some(&FromView::Alive(4)));
}
