//! Arranges the view: the music of each folder, and below it one bar with what
//! plays.

use alloc::{format, string::String, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    field::{Field, Limits},
    flow::{At, Flow},
    font::{Face, Fonts},
    icon::Icon,
    list::Entry,
    paint::{Item, Rect},
    scene::{Button, Drawn, Look, Scene as AnyScene},
    style::{
        AMBER, APART, BODY, BUTTON, GAP, GROUND, HEADING, LINE, MARGIN, MUTED, NEAR, RAISED, ROW,
        SMALL, TEXT,
    },
};
use evolos_protocol::Playing;

use crate::{
    shown::{groups, title},
    state::{Action, Open, Player},
};

type Scene<'a> = AnyScene<'a, Action>;

const LIST: i32 = 760;
/// Height of the strip with the button that closes the view.
const STRIP: i32 = 60;
/// From this width on, everything in the bar is beside each other.
const WIDE: i32 = 860;
/// A small text and a slider below it.
const SLIDER: i32 = SMALL.1 + 28;
const VOLUME: i32 = 150;
const NAME: i32 = 260;

impl Player {
    pub fn view(&mut self, fonts: &mut Fonts, (width, height): (i32, i32)) -> Vec<Item> {
        let whole = Rect::new(0, 0, width, height);
        let mut scene = Scene::new(fonts, whole);
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        scene.fill(whole, 0, GROUND);
        // First, so that the keyboard does not have to pass the whole list.
        let bar = self.draw_bar(&mut scene, whole);
        let above = Rect::new(0, 0, width, (height - bar).max(0));
        if self.files.is_empty() {
            self.draw_nothing(&mut scene, above);
        } else {
            self.draw_list(&mut scene, above);
        }
        draw_close(&mut scene, whole);
        let Drawn { items, hits, stops } = scene.finish();
        (self.hits, self.stops) = (hits, stops);
        let is_there = |focus: &Action| self.stops.iter().any(|stop| stop.action == *focus);
        self.focus = self.focus.filter(is_there);
        items
    }

    /// Says what is missing, and what a person can do about it.
    fn draw_nothing(&self, scene: &mut Scene, whole: Rect) {
        let width = 480.min(whole.width - 2 * MARGIN).max(1);
        let at = At::new((whole.width - width) / 2, whole.height * 3 / 10, width);
        let cells = Button::new(Some(Action::ShowCells), "Show the cells", Look::Outlined);
        let (title, text, button) = if !self.is_there {
            let text = "If this takes long, look at the cells. There you can start one again that \
                        has failed.";
            ("The storage is starting", text, Some(cells))
        } else if self.is_searching {
            ("Looking for music", "It appears here in a moment.", None)
        } else {
            let text = "Plug in a stick with music. EvolOS plays MP3, FLAC, Ogg Vorbis and WAV.";
            ("No music yet", text, None)
        };
        let mut flow = Flow::new(at);
        flow.add(|at| scene.empty(at, title, text, button.as_slice()));
        flow.add(|at| self.draw_hints(scene, at));
    }

    fn draw_hints(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        if self.sound.is_some_and(|sound| !sound.has_output) {
            let text = "EvolOS plays through sound that is built into the PC. It finds none here \
                        that it can use.";
            flow.add(|at| scene.alert(at, Tone::Warning, "Nothing to play on", text));
        }
        if !self.is_all {
            let text = "There is more music than this list can show, or EvolOS cannot read a part \
                        of the stick.";
            flow.add(|at| scene.alert(at, Tone::Info, "Some music is missing here", text));
        }
        flow.height()
    }

    fn draw_list(&mut self, scene: &mut Scene, whole: Rect) {
        let width = LIST.min(whole.width - 2 * MARGIN).max(1);
        let at = At::new((whole.width - width) / 2, MARGIN, width);
        let mut head = Flow::new(at);
        head.add(|at| scene.heading(at, 1, "Music"));
        if self.has_search() {
            let mut search = take(&mut self.search);
            let field = Field {
                placeholder: "Search by name or folder",
                ..Field::default()
            };
            head.add(|at| scene.field(at, &field, &mut search, Some(Action::Search)));
            self.search = search;
        }
        let top = at.y + head.height() + NEAR;
        // On a tiny screen, everything scrolls out of the way instead.
        let area = Rect::new(0, top, whole.width, (whole.height - top).max(ROW));
        let places = self.places();
        let mut scroll = take(&mut self.list);
        scene.scroll(area, width, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_hints(scene, at));
            flow.add(|at| self.draw_folders(scene, at, &places));
            flow.height()
        });
        self.list = scroll;
    }

    fn draw_folders(&self, scene: &mut Scene, at: At, places: &[usize]) -> i32 {
        if places.is_empty() {
            return scene.empty(at, "Nothing fits", "Change the search.", &[]);
        }
        let now = self.place_of_open();
        let mut y = at.y;
        for group in groups(&self.files, places) {
            let places = &places[group.places];
            if y > at.y {
                y += APART;
            }
            let folder = &self.files[places[0]].folder;
            if !folder.is_empty() {
                let name = Rect::new(at.x, y, at.width, HEADING.1);
                if !name.intersection(scene.clip).is_empty() {
                    let shown = scene.shortened(HEADING, Face::Bold, folder, at.width);
                    scene.text((at.x, y), HEADING, Face::Bold, TEXT, &shown);
                }
                y += HEADING.1 + NEAR;
            }
            let entries = places.iter().map(|&place| {
                let file = &self.files[place];
                let is_open = now == Some(place);
                Entry {
                    title: title(file),
                    trailing: match &self.open {
                        Some(open) if is_open => word(open),
                        _ => "",
                    },
                    is_selected: is_open,
                    action: Some(Action::Open(file.number)),
                    ..Entry::default()
                }
            });
            let entries: Vec<Entry<Action>> = entries.collect();
            y += scene.list(At { y, ..at }, &entries);
        }
        y - at.y
    }

    /// Returns its height. Without music there is no bar.
    fn draw_bar(&self, scene: &mut Scene, whole: Rect) -> i32 {
        let Some(open) = &self.open else {
            return 0;
        };
        let is_wide = whole.width >= WIDE;
        let lines = if is_wide {
            SLIDER
        } else {
            SLIDER + GAP + SLIDER
        };
        let height = lines + 2 * GAP;
        let top = whole.bottom() - height;
        let width = (whole.width - 2 * MARGIN).max(1);
        scene.fill(Rect::new(0, top, whole.width, height), 0, RAISED);
        scene.fill(Rect::new(0, top, whole.width, 1), 0, LINE);
        let (x, y) = (MARGIN, top + GAP);

        let (icon, look) = match open.plays() {
            true => (Icon::Pause, Look::Outlined),
            false => (Icon::Play, Look::Strong),
        };
        let action = self.may_toggle().then_some(Action::Toggle);
        let down = (SLIDER - BUTTON) / 2;
        let button = Button::new(action, "", look).icon(icon);
        scene.shortened_button(Rect::new(x, y + down, BUTTON, BUTTON), &button);

        let volume = VOLUME.min(width / 3);
        let name = At::new(x + BUTTON + GAP, y, NAME);
        let right = MARGIN + width;
        // A sentence about a problem takes the place of the slider.
        let room = right - volume - APART - name.x;
        let (name, position) = match (is_wide, self.length()) {
            (true, Some(_)) => {
                let from = name.x + NAME + APART;
                let width = right - volume - APART - from;
                (name, Some(At::new(from, y, width)))
            }
            (true, None) => (At::new(name.x, y, room), None),
            (false, _) => {
                let below = At::new(MARGIN, y + SLIDER + GAP, width);
                (At::new(name.x, y, room), Some(below))
            }
        };
        self.draw_name(scene, name, open);
        if let Some(at) = position {
            self.draw_position(scene, at);
        }
        self.draw_volume(scene, At::new(right - volume, y, volume));
        height
    }

    fn draw_name(&self, scene: &mut Scene, at: At, open: &Open) {
        let width = at.width.max(1);
        let below = match (self.problem(), open.state.artist.as_str(), self.length()) {
            (Some(problem), ..) => (problem.into(), AMBER),
            // Without a length there is no slider that shows it.
            (_, _, None) if open.state.position > 0 => (time(open.state.position), MUTED),
            (_, "", _) => (open.file.folder.clone(), MUTED),
            (_, artist, _) => (artist.into(), MUTED),
        };
        let has_below = !below.0.is_empty();
        let height = BODY.1 + i32::from(has_below) * SMALL.1;
        let y = at.y + (SLIDER - height) / 2;
        let name = self.name().unwrap_or_default();
        let name = scene.shortened(BODY, Face::Bold, name, width);
        scene.text((at.x, y), BODY, Face::Bold, TEXT, &name);
        if has_below {
            let text = scene.shortened(SMALL, Face::Regular, &below.0, width);
            scene.text((at.x, y + BODY.1), SMALL, Face::Regular, below.1, &text);
        }
    }

    fn draw_position(&self, scene: &mut Scene, at: At) {
        let Some(length) = self.length() else {
            return;
        };
        let position = self.position();
        scene.slider(
            at,
            &time(position),
            position as f64,
            self.limits(1000.0),
            &time(length),
            Some(Action::Position),
        );
    }

    fn draw_volume(&self, scene: &mut Scene, at: At) {
        let Some(sound) = self.sound.filter(|sound| sound.has_output) else {
            return;
        };
        let volume = self.volume();
        let shown = match sound.is_muted {
            true => "Muted".into(),
            false => format!("{volume} %"),
        };
        let limits = Limits {
            least: 0.0,
            most: 100.0,
            step: 5.0,
        };
        let action = Some(Action::Volume);
        scene.slider(at, "Volume", volume.into(), limits, &shown, action);
    }
}

fn word(open: &Open) -> &'static str {
    match open.state.playing {
        _ if open.has_failed() => "",
        Playing::Opens => "Opens",
        Playing::Plays => "Plays",
        Playing::Pauses => "Paused",
        Playing::Ended | Playing::Failed(_) => "",
    }
}

/// Such as 3:07 or 1:02:03.
pub(crate) fn time(milliseconds: u64) -> String {
    let seconds = milliseconds / 1000;
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    match minutes / 60 {
        0 => format!("{minutes}:{seconds:02}"),
        hours => format!("{hours}:{:02}:{seconds:02}", minutes % 60),
    }
}

fn draw_close(scene: &mut Scene, whole: Rect) {
    let place = (STRIP - BUTTON) / 2;
    let at = At::new(whole.width - place - BUTTON, place, BUTTON);
    let button = Button::new(Some(Action::Close), "", Look::Quiet).icon(Icon::Close);
    scene.buttons(at, &[button]);
}
