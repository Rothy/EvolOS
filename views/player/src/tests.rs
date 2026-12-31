use evolos_actions::Layout;
use evolos_elements::{
    font::Fonts,
    paint::{Rect, Shape},
};
use evolos_protocol::{
    Key, OwnFile, OwnFilesEvent, OwnFilesRequest, PlayerProblem, PlayerRequest, PlayerState,
    Playing, keys,
};

use crate::{Action, Order, Player, Wish};

const SIZE: (i32, i32) = (1366, 768);
const NARROW: (i32, i32) = (480, 640);

pub(crate) fn tell(view: &mut Player, first: u32, names: &[(&str, &str)]) {
    view.files_event(OwnFilesEvent::Begin);
    for (number, (folder, name)) in (first..).zip(names) {
        view.files_event(OwnFilesEvent::File(OwnFile {
            number,
            folder: (*folder).into(),
            name: (*name).into(),
            bytes: 1000,
        }));
    }
    view.files_event(OwnFilesEvent::End { is_all: true });
}

/// Two folders, one with three songs.
pub(crate) fn with_music() -> Player {
    let mut view = Player::default();
    view.files_connected();
    view.begin();
    let names = [
        ("Summer", "Track 10.mp3"),
        ("Summer", "Track 2.mp3"),
        ("Summer", "Track 1.flac"),
        ("Autumn", "Rain.ogg"),
    ];
    tell(&mut view, 1, &names);
    view.set_sound(Some((true, 50, false)));
    view.take_orders();
    view
}

pub(crate) fn state(file: u32, position: u64, playing: Playing) -> PlayerState {
    PlayerState {
        file: Some(file),
        title: String::new(),
        artist: "Somebody".into(),
        position,
        length: Some(200_000),
        playing,
    }
}

pub(crate) fn playing(file: u32) -> Player {
    let mut view = with_music();
    view.act(Action::Open(file));
    view.player_state(state(file, 10_000, Playing::Plays));
    view.take_orders();
    view
}

fn open(file: u32) -> Order {
    Order::Files(OwnFilesRequest::Open(file))
}

fn texts(view: &mut Player, size: (i32, i32)) -> Vec<String> {
    let items = view.view(&mut Fonts::new(), size).into_iter();
    let texts = items.filter_map(|item| match item.shape {
        Shape::Text { text, .. } => Some(text),
        _ => None,
    });
    texts.collect()
}

fn says(view: &mut Player, text: &str) -> bool {
    let all = texts(view, SIZE).join(" ");
    let words: Vec<&str> = all.split_whitespace().collect();
    words.join(" ").contains(text)
}

fn press(view: &mut Player, usage: u8) -> Option<Action> {
    view.view(&mut Fonts::new(), SIZE);
    let key = Key {
        usage,
        ..Key::default()
    };
    let action = view.key(&mut Fonts::new(), key, Layout::Us);
    if let Some(action) = action {
        view.act(action);
    }
    action
}

fn area(view: &mut Player, action: Action) -> Rect {
    view.view(&mut Fonts::new(), SIZE);
    let hits = view.hits.iter().filter(|(_, one)| *one == action);
    hits.map(|(area, _)| *area)
        .next_back()
        .expect("it is there")
}

fn point(view: &mut Player, x: i32, y: i32, button: bool) {
    if let Some(action) = view.point(&mut Fonts::new(), (x, y), button) {
        view.act(action);
    }
}

#[test]
fn nobody_searches_before_a_person_wants_music() {
    let mut view = Player::default();
    view.files_connected();
    assert_eq!(view.take_orders(), []);
    view.begin();
    let [Order::Files(OwnFilesRequest::Find(endings))] = &view.take_orders()[..] else {
        panic!("it searches once");
    };
    assert!(endings.contains(&"mp3".into()));
    view.begin();
    assert_eq!(view.take_orders(), []);
    assert!(says(&mut view, "Looking for music"));
    tell(&mut view, 1, &[]);
    assert!(says(&mut view, "No music yet"));
    // The storage started again.
    view.files_lost();
    assert!(says(&mut view, "The storage is starting"));
    view.files_connected();
    assert_eq!(view.take_orders().len(), 1);
}

#[test]
fn music_is_sorted_by_folder_and_number() {
    let mut view = with_music();
    let mut texts = texts(&mut view, SIZE);
    // The button that closes it has only an icon.
    texts.retain(|text| !text.is_empty());
    let names = ["Autumn", "Rain", "Summer", "Track 1", "Track 2", "Track 10"];
    assert_eq!(texts, [&["Music"], &names[..]].concat());
}

#[test]
fn a_click_plays_and_the_bar_shows_it() {
    let mut view = with_music();
    let song = area(&mut view, Action::Open(2));
    for button in [true, false] {
        point(&mut view, song.x + 5, song.y + 5, button);
    }
    assert_eq!(view.take_orders(), [open(2)]);
    assert!(view.plays());
    // The player still speaks of the one before.
    view.player_state(state(1, 99_000, Playing::Plays));
    assert!(!says(&mut view, "1:39"));
    view.player_state(state(2, 65_000, Playing::Plays));
    for text in ["1:05", "3:20", "Track 2", "Somebody", "Plays", "50 %"] {
        assert!(says(&mut view, text), "{text}");
    }
    view.act(Action::Toggle);
    assert_eq!(view.take_orders(), [Order::Player(PlayerRequest::Pause)]);
    view.player_state(state(2, 65_000, Playing::Pauses));
    assert!(!view.plays());
    view.act(Action::Open(2));
    assert_eq!(view.take_orders(), [Order::Player(PlayerRequest::Play)]);
}

#[test]
fn a_folder_plays_to_its_end() {
    let mut view = playing(3);
    let mut order = Vec::new();
    for file in [3, 2, 1] {
        view.player_state(state(file, 200_000, Playing::Ended));
        view.player_state(state(file, 200_000, Playing::Ended));
        order.extend(view.take_orders());
    }
    assert_eq!(order, [open(2), open(1)]);
    view.act(Action::Toggle);
    assert_eq!(view.take_orders(), [Order::Player(PlayerRequest::Play)]);
}

#[test]
fn a_slider_jumps_when_it_is_let_go() {
    let mut view = playing(1);
    let slider = area(&mut view, Action::Position);
    let y = slider.y + slider.height / 2;
    let middle = slider.x + slider.width / 2;
    point(&mut view, slider.x + 20, y, true);
    // The pointer may leave the slider while the button is down.
    point(&mut view, middle, y - 300, true);
    assert_eq!(view.take_orders(), []);
    assert!(says(&mut view, "1:40"));
    point(&mut view, middle, y - 300, false);
    let to = Order::Player(PlayerRequest::Jump(100_000));
    assert_eq!(view.take_orders(), [to]);
    // Old news do not move it back.
    view.player_state(state(1, 10_250, Playing::Plays));
    assert!(says(&mut view, "1:40"));
    for _ in 0..2 {
        view.player_state(state(1, 101_000, Playing::Plays));
    }
    assert!(says(&mut view, "1:41"));
    // A card came above the view.
    point(&mut view, middle, y, true);
    point(&mut view, -1, -1, false);
    assert_eq!(view.take_orders(), []);
}

#[test]
fn the_volume_can_be_heard_while_it_moves() {
    let mut view = playing(1);
    let slider = area(&mut view, Action::Volume);
    let y = slider.y + slider.height / 2;
    point(&mut view, slider.right() - 1, y, true);
    point(&mut view, slider.right() - 1, y, true);
    point(&mut view, slider.right() - 1, y, false);
    let volume = |is_last| Order::Volume {
        volume: 100,
        is_last,
    };
    assert_eq!(view.take_orders(), [volume(false), volume(true)]);
    view.set_sound(Some((true, 40, true)));
    assert!(says(&mut view, "Muted"));
}

#[test]
fn the_keyboard_can_do_everything() {
    let mut view = with_music();
    press(&mut view, keys::DOWN);
    press(&mut view, keys::DOWN);
    assert_eq!(press(&mut view, keys::ENTER), Some(Action::Open(3)));
    assert_eq!(view.take_orders(), [open(3)]);
    view.player_state(state(3, 10_000, Playing::Plays));
    view.leave_focus();
    assert_eq!(press(&mut view, keys::SPACE), Some(Action::Toggle));
    view.take_orders();
    view.focus = Some(Action::Position);
    press(&mut view, keys::RIGHT);
    press(&mut view, keys::RIGHT);
    let jumps = [15_000, 20_000].map(|to| Order::Player(PlayerRequest::Jump(to)));
    assert_eq!(view.take_orders(), jumps);
    view.focus = Some(Action::Volume);
    press(&mut view, keys::LEFT);
    let quieter = Order::Volume {
        volume: 45,
        is_last: true,
    };
    assert_eq!(view.take_orders(), [quieter]);
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Close));
}

#[test]
fn a_file_that_cannot_be_played_says_why() {
    let mut view = playing(1);
    view.player_state(state(1, 0, Playing::Failed(PlayerProblem::Unknown)));
    assert!(says(&mut view, "This file is damaged"));
    assert_eq!(
        view.take_orders(),
        [],
        "the others do not begin by themselves"
    );
    view.act(Action::Toggle);
    assert_eq!(view.take_orders(), [open(1)]);
    // The cell itself ended.
    view.player_connected();
    assert!(says(&mut view, "The player ended with this file"));
    view.player_state(PlayerState::default());
    view.act(Action::Open(2));
    assert_eq!(view.take_orders(), [open(2)]);
    assert!(!says(&mut view, "The player ended with this file"));
}

#[test]
fn a_stick_comes_back_with_new_numbers() {
    let mut view = playing(2);
    view.player_state(state(2, 5000, Playing::Failed(PlayerProblem::Unreadable)));
    tell(&mut view, 5, &[]);
    assert!(says(&mut view, "Check whether the stick is plugged in"));
    view.act(Action::Toggle);
    assert_eq!(view.take_orders(), []);
    tell(&mut view, 5, &[("Summer", "Track 2.mp3")]);
    view.act(Action::Toggle);
    assert_eq!(view.take_orders(), [open(5)]);
}

#[test]
fn a_long_list_has_a_search() {
    let mut view = with_music();
    assert!(!view.stops.iter().any(|stop| stop.action == Action::Search));
    let names: Vec<String> = (0..2000)
        .map(|number| format!("Song {number}.mp3"))
        .collect();
    let names: Vec<(&str, &str)> = names.iter().map(|name| ("All", name.as_str())).collect();
    tell(&mut view, 1, &names);
    view.view(&mut Fonts::new(), SIZE);
    assert!(view.stops.iter().any(|stop| stop.action == Action::Search));
    for letter in [keys::DIGIT_1, keys::DIGIT_1 + 1, keys::DIGIT_1 + 2] {
        press(&mut view, letter);
    }
    let texts = texts(&mut view, SIZE);
    let songs: Vec<&String> = texts
        .iter()
        .filter(|text| text.starts_with("Song"))
        .collect();
    assert_eq!(songs[..2], ["Song 123", "Song 1123"]);
}

#[test]
fn a_sentence_does_the_same_as_the_bar() {
    let mut view = with_music();
    assert!(view.follow(&Wish::Pause).is_err());
    assert!(view.has("rain autumn") && !view.has("chess") && !view.has(" "));
    assert_eq!(view.follow(&Wish::Play("rain".into())), Ok(()));
    assert_eq!(view.take_orders(), [open(4)]);
    view.player_state(state(4, 60_000, Playing::Plays));
    for (wish, to) in [
        (Wish::Jump(180_000), 180_000),
        (Wish::Skip(-30_000), 150_000),
        (Wish::Skip(-900_000), 0),
        (Wish::Jump(u64::MAX), 200_000),
    ] {
        assert_eq!(view.follow(&wish), Ok(()));
        assert_eq!(view.take_orders(), [Order::Player(PlayerRequest::Jump(to))]);
    }
    assert!(
        view.follow(&Wish::Next).is_err(),
        "it is alone in its folder"
    );
}

#[test]
fn everything_fits_on_a_narrow_screen() {
    for size in [NARROW, SIZE, (320, 240), (1, 1)] {
        let mut view = playing(1);
        let long = "A very long name ".repeat(12);
        view.player_state(PlayerState {
            title: long.clone(),
            artist: long,
            ..state(1, 3_600_000, Playing::Plays)
        });
        view.view(&mut Fonts::new(), size);
        if size.0 < 100 {
            continue;
        }
        let whole = Rect::new(0, 0, size.0, size.1);
        for (area, action) in &view.hits {
            assert_eq!(area.intersection(whole), *area, "{action:?} {size:?}");
        }
        let bar = [Action::Toggle, Action::Position, Action::Volume];
        let areas = bar.map(|action| {
            let hit = view.hits.iter().find(|(_, one)| *one == action);
            hit.expect("the bar is there").0
        });
        for (index, one) in areas.iter().enumerate() {
            for other in &areas[..index] {
                assert!(one.intersection(*other).is_empty(), "{size:?}");
            }
        }
    }
}
