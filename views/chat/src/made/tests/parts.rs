//! Views in parts, which models outside build.

use super::*;
use evolos_elements::font::Fonts;
use evolos_protocol::Format;

const BOXES: &str = r##"=== view
{"title":"Boxes","values":{"a":1,"x":10,"list":[1]},"content":[
{"row":[{"button":"More","do":"more()"},{"text":"= {a}"}]},
{"board":[400,300],"background":"#0b5b46","content":[
{"rect":[200,100,150,150],"fill":"#ffffff","drop":"x = 200"},
{"element":"box","at":["x",10],"key":"'box'","drag":"'box'"}]}]}
=== element box
{"size":[80,80],"content":[{"rect":[0,0,80,80],"fill":"#cc3333"}]}
=== processes
// Adds one.
function more() {
  a += 1;
  if (a === 40) list = null;
  if (a === 41) a = list.length;
}
"##;

const CLOCK: &str = r#"=== view
{"title":"Ball","values":{"x":0,"runs":false},"every":[{"seconds":0.03,"if":"runs","do":"x = (x + 1) % 300"}],"content":[
{"button":"Go","do":"runs = !runs"},
{"board":[400,300],"content":[{"circle":["x",50,20],"fill":"red"}]}]}
"#;

fn begins(app: &mut App, format: Format) {
    app.model(ModelEvent::Begins { chat: 0, format });
}

fn wished() -> App {
    let mut app = started();
    write(&mut app, WISH);
    press(&mut app, keys::ENTER);
    app.take_effects();
    app
}

fn built(description: &str) -> App {
    let mut app = wished();
    begins(&mut app, Format::Parts);
    answer(&mut app, description, End::Finished);
    app.take_effects();
    app
}

#[test]
fn trying_a_view_is_no_silence() {
    let mut app = wished();
    let signs = std::rc::Rc::new(core::cell::Cell::new(0));
    let count = signs.clone();
    app.when_at_work(move || count.set(count.get() + 1));
    begins(&mut app, Format::Parts);
    assert_eq!(signs.get(), 0);
    answer(&mut app, BOXES, End::Finished);
    assert!(signs.get() > 10, "{}", signs.get());
}

fn later(app: &mut App, seconds: f64) {
    app.tick(app.now + Duration::from_secs_f64(seconds));
    app.view();
}

/// What the model gets to correct, if anything.
fn problems(app: &mut App) -> String {
    let effects = app.take_effects().into_iter();
    let texts = effects.filter_map(|effect| match effect {
        Effect::Model(ModelRequest::Repair { text, .. }) => Some(text),
        _ => None,
    });
    texts.collect()
}

#[test]
fn a_view_in_parts_shows_what_is_done_and_opens() {
    let mut app = wished();
    begins(&mut app, Format::Parts);
    app.model(ModelEvent::Thinking { chat: 0 });
    later(&mut app, 83.0);
    assert!(shows(&mut app, "Building. Thinking. 1:23 minutes."));
    let mut seen = Vec::new();
    for letter in BOXES.chars() {
        app.model(text(0, &letter.to_string()));
        let shown = texts(&mut app).join(" ");
        assert!(!shown.contains(['{', '=']), "{shown}");
        seen.push(shown);
    }
    for part in [
        "Boxes",
        "1 element so far.",
        "1 element and 1 process so far.",
    ] {
        assert!(seen.iter().any(|shown| shown.contains(part)), "{part}");
    }
    app.model(done(0, End::Finished, 90));
    assert_eq!(app.view, View::Made(Origin::Message(1)));
    assert!(shows(&mut app, "= 1"));
    press(&mut app, keys::TAB);
    press(&mut app, keys::ENTER);
    assert!(shows(&mut app, "= 2"));
}

#[test]
fn a_broken_view_goes_back_to_the_model_before_anybody_sees_it() {
    let mut app = wished();
    begins(&mut app, Format::Parts);
    let broken = BOXES.replace("a += 1", "a += on");
    answer(&mut app, &broken, End::Finished);
    assert_eq!(app.view, View::Chat);
    let problems = problems(&mut app);
    assert!(problems.contains("on"), "{problems}");
    assert!(shows(&mut app, "Boxes") && shows(&mut app, "Correcting."));
    assert!(is_shown(&mut app, Action::Stop));

    begins(&mut app, Format::Repair);
    let processes = &BOXES[BOXES.find("=== processes").unwrap()..];
    answer(&mut app, processes, End::Finished);
    assert_eq!(app.view, View::Made(Origin::Message(1)));
    assert!(shows(&mut app, "Boxes") && shows(&mut app, "= 1"));
    assert!(app.messages[1].text.contains("=== element box"));
}

#[test]
fn a_view_that_stays_broken_says_what_is_wrong() {
    let mut app = wished();
    begins(&mut app, Format::Parts);
    let broken = BOXES.replace("a += 1", "a += on");
    answer(&mut app, &broken, End::Finished);
    app.model(done(0, End::Unable, 90));
    assert_eq!(app.view, View::Chat);
    assert!(shows(&mut app, "The view does not work: "));
    assert!(shows(&mut app, "on"));
    app.take_effects();
    click(&mut app, Action::TryAgain);
    assert_eq!(asked(&mut app), [view(0), say(0, WISH)]);
}

#[test]
fn another_model_can_begin_again_in_the_other_format() {
    let mut app = wished();
    begins(&mut app, Format::Parts);
    app.model(text(0, &BOXES[..200]));
    begins(&mut app, Format::Json);
    assert!(app.messages[1].text.is_empty() && !shows(&mut app, "Boxes"));
    answer(&mut app, VIEW, End::Finished);
    assert!(shows(&mut app, "Thing") && shows(&mut app, "= 1"));
}

#[test]
fn a_change_of_parts_keeps_what_the_user_did() {
    let mut app = built(BOXES);
    press(&mut app, keys::TAB);
    press(&mut app, keys::ENTER);
    assert!(shows(&mut app, "= 2"));
    change(&mut app, "blue");
    let open = app
        .take_effects()
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Model(ModelRequest::Open { text, .. }) => Some(text),
            _ => None,
        });
    assert!(open.collect::<String>().contains("=== element box"));
    begins(&mut app, Format::Parts);
    let element = &BOXES[BOXES.find("=== element").unwrap()..BOXES.find("=== proc").unwrap()];
    answer(
        &mut app,
        &element.replace("#cc3333", "#3333cc"),
        End::Finished,
    );
    assert_eq!(app.view, View::Made(Origin::Message(3)));
    assert!(shows(&mut app, "= 2"));
    assert!(app.messages[3].text.contains("#3333cc"));
    assert!(app.messages[3].text.contains("function more"));
}

#[test]
fn a_view_in_parts_is_there_after_a_restart() {
    let mut app = App::new();
    app.window(WindowEvent::Surface {
        width: 1280,
        height: 800,
    });
    app.model_connected();
    for (user, text) in [(true, WISH), (false, BOXES)] {
        app.model(ModelEvent::History {
            user,
            text: text.into(),
            last: true,
            end: End::Finished,
            view: !user,
        });
    }
    app.model(ready(0));
    assert!(shows(&mut app, "Boxes"));
    click(&mut app, Action::OpenView(1));
    assert!(shows(&mut app, "= 1"));
}

#[test]
fn a_problem_while_it_is_used_can_be_repaired() {
    let mut app = built(BOXES);
    press(&mut app, keys::TAB);
    for _ in 1..40 {
        press(&mut app, keys::ENTER);
    }
    assert!(shows(&mut app, "= 40") && !is_shown(&mut app, Action::RepairView));
    press(&mut app, keys::ENTER);
    assert!(shows(&mut app, "Something went wrong: "));
    click(&mut app, Action::RepairView);
    let asked = format!("{:?}", app.take_effects());
    assert!(asked.contains("Repair this: ") && asked.contains("=== view"));
}

#[test]
fn only_what_moves_wakes_the_chat_often() {
    let mut app = built(CLOCK);
    let fine = Duration::from_millis(100);
    assert!(rest(&mut app).is_none_or(|rest| rest > fine));
    press(&mut app, keys::TAB);
    press(&mut app, keys::ENTER);
    let next = rest(&mut app).unwrap();
    assert!(
        next <= fine && next >= Duration::from_millis(16),
        "{next:?}"
    );
    press(&mut app, keys::ESCAPE);
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
    assert!(rest(&mut app).unwrap() > fine, "nobody sees it");
}

#[test]
fn a_part_of_a_board_follows_the_pointer_to_its_place() {
    let mut app = built(BOXES);
    let red = |app: &mut App| {
        let is_red = |shape: &Shape| {
            let color = match shape {
                Shape::Box { color, .. } => Some(*color),
                Shape::Path { fill, .. } => *fill,
                _ => None,
            };
            color.is_some_and(|color| color & 0xff_ffff == 0xcc_3333)
        };
        let mut shapes = app.view().into_iter().map(|item| item.shape);
        let shape = shapes.find(is_red)?;
        Some(shape.area(&mut Fonts::new()))
    };
    let before = red(&mut app).expect("the box is drawn");
    let (x, y) = (before.x + 20, before.y + 20);
    let scale = f64::from(before.width) / 80.0;
    let there = (x + (220.0 * scale) as i32, y + (110.0 * scale) as i32);
    let pointer = |app: &mut App, (x, y): (i32, i32), pressed| {
        app.window(WindowEvent::Pointer {
            x: x as u32,
            y: y as u32,
            pressed,
        });
        app.view();
    };
    pointer(&mut app, (x, y), false);
    pointer(&mut app, (x, y), true);
    pointer(&mut app, (x + 50, 5), true);
    assert_eq!(
        app.view,
        View::Made(Origin::Message(1)),
        "the header does not take it"
    );
    pointer(&mut app, there, true);
    pointer(&mut app, there, false);
    let picture = Duration::from_millis(16);
    assert_eq!(rest(&mut app), Some(picture), "it glides to its place");
    later(&mut app, 0.02);
    later(&mut app, 2.0);
    assert!(rest(&mut app).is_none_or(|rest| rest > picture));
    let after = red(&mut app).expect("the box is still drawn");
    let moved = f64::from(after.x - before.x) / scale;
    assert!((moved - 190.0).abs() < 3.0, "{before:?} {after:?}");
}
