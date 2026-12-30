//! What a person does in the net, without drawing it.

use core::{
    mem::{replace, take},
    time::Duration,
};
use evolos_actions::Layout;
use evolos_elements::{
    editor::Edit,
    flow::{Scroll, Stop},
    paint::Rect,
};
use evolos_protocol::{Key, keys};
use evolos_setup::{key_of, keyboard};

use super::{
    camera::Camera,
    groups,
    model::{Does, Net, What},
    sensors,
    whole::{Whole, arrange},
    words::Clock,
};
use crate::state::{Action, Automation};

/// From here on, a room is open and its things have names.
pub(super) const OPEN: i32 = 550;
/// A hand trembles so far during a click.
const STILL: i32 = 6;
/// How far a key moves the picture.
const KEY: i32 = 80;

/// What a person does in the net. All numbers are places in the net that is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Open,
    ToList,
    ToWhole,
    /// Puts a node into the middle.
    Select(u32),
    /// The same for one of the places that a node has in the whole net.
    Spot(u32),
    /// Comes closer to a room until it opens.
    Room(u32),
    /// Says more about a connection, or no longer.
    Explain(u32),
    /// Leaves what was opened last.
    Back,
    ShowAll,
    Closer,
    Farther,
}

/// How the net is on the screen now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Form {
    /// The whole net, to zoom and to move.
    #[default]
    Picture,
    /// One node with its neighbors.
    Columns,
    /// Either of them in a small window.
    List,
}

struct Grabbed {
    from: (i32, i32),
    last: (i32, i32),
    is_moving: bool,
}

#[derive(Default)]
pub(crate) struct NetView {
    pub(super) is_open: bool,
    /// In place of the automations of this view.
    given: Option<Net>,
    pub(crate) net: Net,
    pub(super) whole: Whole,
    /// Something has changed since the net was made.
    is_stale: bool,
    pub(crate) selected: Option<u32>,
    /// What was in the middle last. It stays bright in the whole net.
    pub(super) marked: Option<u32>,
    pub(super) explained: Option<u32>,
    /// The group that shows its members.
    opened: Option<u32>,
    pub(super) form: Form,
    pub(super) camera: Camera,
    /// Where the picture is on the screen.
    pub(super) area: Rect,
    pub(super) scroll: Scroll,
    pointer: (i32, i32),
    grabbed: Option<Grabbed>,
    /// The time on the wall and the steady clock at the same moment.
    wall: Option<(Duration, Duration)>,
}

impl NetView {
    /// The sensors are other ones now, or have another state.
    pub fn changed(&mut self) {
        self.is_stale = true;
    }

    /// Whoever opens the view again begins with the list.
    pub fn close(&mut self) {
        self.is_open = false;
        self.let_go();
    }

    pub fn let_go(&mut self) {
        self.grabbed = None;
    }

    pub fn wheel(&mut self, steps: i32) {
        match self.form {
            Form::Picture => {
                let is_inside = self.area.contains(self.pointer);
                let place = if is_inside {
                    self.pointer
                } else {
                    self.center()
                };
                self.camera.closer(steps, place);
            }
            Form::Columns | Form::List => self.scroll.wheel(steps),
        }
    }

    /// Follows the pointer. Returns whether it moves the picture, so that the end of
    /// the click selects nothing.
    pub fn point(&mut self, place: (i32, i32), button: bool, begins: bool) -> bool {
        self.pointer = place;
        if !button || self.form != Form::Picture {
            self.grabbed = None;
            return false;
        }
        if begins && self.area.contains(place) {
            self.grabbed = Some(Grabbed {
                from: place,
                last: place,
                is_moving: false,
            });
        }
        let Some(grabbed) = &mut self.grabbed else {
            return false;
        };
        let far = |one: i32, two: i32| (one - two).abs() > STILL;
        grabbed.is_moving |= far(place.0, grabbed.from.0) || far(place.1, grabbed.from.1);
        if grabbed.is_moving {
            let last = replace(&mut grabbed.last, place);
            self.camera.drag(place.0 - last.0, place.1 - last.1);
        }
        grabbed.is_moving
    }

    /// What a step means now. Its number is another one as soon as the net is built anew.
    pub(crate) fn about(&self, step: Step) -> u64 {
        let node = |number: u32| self.net.node(number).map(|node| (&node.what, &node.name));
        match step {
            Step::Select(number) => key_of(&node(number)),
            Step::Spot(number) => {
                let spot = self.whole.spots.get(number as usize);
                key_of(&spot.and_then(|spot| node(spot.node)))
            }
            Step::Room(number) => {
                let room = self.whole.rooms.get(number as usize);
                key_of(&room.map(|room| room.name(&self.net)))
            }
            Step::Explain(number) => {
                let link = self.net.links().get(number as usize);
                key_of(&link.map(|link| (node(link.from), &link.does, node(link.to))))
            }
            Step::Back => key_of(&(self.explained.is_some(), self.selected.and_then(node))),
            Step::Open
            | Step::ToList
            | Step::ToWhole
            | Step::ShowAll
            | Step::Closer
            | Step::Farther => 0,
        }
    }

    /// Brings what has the focus now into sight.
    pub fn show(&mut self, stop: &Stop<Action>) {
        if self.form != Form::Picture {
            self.scroll.show(stop);
        } else if stop.clip == self.area {
            self.camera.show(stop.area);
        }
    }

    pub(super) fn clock(&self, now: Duration) -> Clock {
        let wall = self.wall;
        Clock {
            now,
            wall: wall.map(|(wall, then)| wall + now.saturating_sub(then)),
        }
    }

    /// The whole net says nothing more than its only thing.
    pub(super) fn has_several(&self) -> bool {
        self.only_thing().is_none()
    }

    fn only_thing(&self) -> Option<u32> {
        let mut things = (0..).zip(self.net.nodes());
        let mut things = things
            .by_ref()
            .filter(|(number, node)| node.what.is_thing() && !self.is_only_member(*number));
        let (first, _) = things.next()?;
        things.next().is_none().then_some(first)
    }

    /// It is there because its group is open, and has no automation of its own.
    fn is_only_member(&self, node: u32) -> bool {
        let net = &self.net;
        let from = net.links_from(node);
        let belongs = |link: &u32| net.links()[*link as usize].does == Does::BelongsTo;
        !from.is_empty() && from.iter().all(belongs) && net.links_to(node).is_empty()
    }

    /// A group is open while it or one of its members is in the middle.
    fn open_group(&mut self) {
        let selected = self.selected.and_then(|node| self.net.node(node));
        let opened = match selected.map(|node| &node.what) {
            Some(What::Group(number)) => Some(*number),
            Some(_) => self.opened.filter(|&number| {
                let group = self.net.find(&What::Group(number));
                let links = self.selected.map(|node| self.net.links_from(node));
                let mut links = links.into_iter().flatten();
                links.any(|&link| Some(self.net.links()[link as usize].to) == group)
            }),
            None => None,
        };
        if opened != self.opened {
            self.opened = opened;
            self.changed();
        }
    }

    fn center(&self) -> (i32, i32) {
        let area = self.area;
        (area.x + area.width / 2, area.y + area.height / 2)
    }

    /// Where the keyboard goes on in the whole net.
    fn place_of(&self, node: u32) -> Option<Step> {
        let spot = self.whole.spots.iter().position(|spot| spot.node == node)?;
        Some(if self.camera.zoom >= OPEN {
            Step::Spot(spot as u32)
        } else {
            Step::Room(self.whole.spots[spot].room)
        })
    }
}

impl Automation {
    /// What a clock on the wall shows at the moment of the last tick, in
    /// milliseconds since 1970. Without it, the net says how long ago something was.
    pub fn set_clock(&mut self, on_the_wall: Option<u64>) {
        let wall = on_the_wall.map(Duration::from_millis);
        self.net.wall = wall.map(|wall| (wall, self.now));
    }

    /// Shows this net in place of the automations of this view.
    pub fn show_net(&mut self, net: Net) {
        self.net.given = Some(net);
        self.net.changed();
        self.act(Action::Net(Step::Open));
    }

    pub(crate) fn is_net_shown(&self) -> bool {
        self.net.is_open && (self.net.given.is_some() || !self.is_empty())
    }

    pub(super) fn refresh_net(&mut self) {
        if !take(&mut self.net.is_stale) {
            return;
        }
        let given = self.net.given.clone();
        let new = given.unwrap_or_else(|| {
            let mut net = sensors::net(&self.sensors);
            groups::add(&mut net, self, self.net.opened);
            net
        });
        if new.is_built_like(&self.net.net) {
            self.net.net = new;
            return;
        }
        let old_whole = replace(&mut self.net.whole, arrange(&new));
        let old = replace(&mut self.net.net, new);
        let (net, whole) = (&self.net.net, &self.net.whole);
        let node = |number: u32| net.find(&old.node(number)?.what);
        let link = |number: u32| {
            let old = old.links().get(number as usize)?;
            let ends = (node(old.from)?, node(old.to)?);
            let is_it = |one: &&u32| {
                let link = &net.links()[**one as usize];
                (link.from, link.to) == ends && link.does == old.does
            };
            net.links_to(ends.1).iter().find(is_it).copied()
        };
        let spot = |number: u32| {
            let node = node(old_whole.spots.get(number as usize)?.node)?;
            whole.spots.iter().position(|spot| spot.node == node)
        };
        let room = |number: u32| {
            let name = old_whole.rooms.get(number as usize)?.name(&old);
            whole.rooms.iter().position(|room| room.name(net) == name)
        };
        let focus = match self.focus {
            Some(Action::Net(step)) => match step {
                Step::Select(number) => node(number).map(Step::Select),
                Step::Explain(number) => link(number).map(Step::Explain),
                Step::Spot(number) => spot(number).map(|spot| Step::Spot(spot as u32)),
                Step::Room(number) => room(number).map(|room| Step::Room(room as u32)),
                step => Some(step),
            }
            .map(Action::Net),
            other => other,
        };
        let selected = self.net.selected.and_then(node);
        let marked = self.net.marked.and_then(node);
        let explained = self.net.explained.and_then(link);
        (self.net.selected, self.net.marked) = (selected, marked);
        self.net.explained = explained;
        self.go(focus);
        // The old numbers mean something else now.
        (self.hover, self.pressed) = (None, None);
    }

    pub(crate) fn step(&mut self, step: Step) {
        let has_focus = self.focus.is_some();
        let next = match step {
            Step::Open => {
                self.net.is_open = true;
                self.net.selected = None;
                self.net.open_group();
                self.refresh_net();
                self.net.selected = self.net.only_thing();
                self.net.open_group();
                (self.net.marked, self.net.explained) = (None, None);
                self.net.camera = Camera::default();
                self.net.scroll = Scroll::default();
                self.net.selected.map(Step::Select)
            }
            Step::ToList => {
                self.net.close();
                Some(Step::Open)
            }
            Step::ToWhole => {
                self.net.marked = self.net.selected.take().or(self.net.marked);
                self.net.explained = None;
                self.net.open_group();
                self.net.scroll = Scroll::default();
                self.show_marked();
                let marked = self.net.marked;
                marked.and_then(|node| match self.net.form {
                    Form::List => Some(Step::Select(node)),
                    _ => self.net.place_of(node),
                })
            }
            Step::Select(node) => {
                if self.net.net.node(node).is_none() {
                    return;
                }
                if self.net.selected != Some(node) {
                    self.net.explained = None;
                    self.net.scroll = Scroll::default();
                }
                self.net.selected = Some(node);
                self.net.open_group();
                Some(step)
            }
            Step::Spot(spot) => {
                if let Some(spot) = self.net.whole.spots.get(spot as usize) {
                    self.step(Step::Select(spot.node));
                }
                return;
            }
            Step::Room(room) => {
                let Some(room) = self.net.whole.rooms.get(room as usize) else {
                    return;
                };
                self.net.camera.go_to(room.area, OPEN);
                Some(Step::Spot(room.spots.start as u32))
            }
            Step::Explain(link) => {
                let is_open = self.net.explained == Some(link);
                self.net.explained = (!is_open).then_some(link);
                Some(step)
            }
            Step::Back => {
                return if self.net.explained.take().is_some() {
                } else if self.net.selected.is_some() && self.net.has_several() {
                    self.step(Step::ToWhole);
                } else {
                    self.step(Step::ToList);
                };
            }
            Step::ShowAll => {
                self.net.camera.show_all();
                Some(step)
            }
            Step::Closer | Step::Farther => {
                let steps = if step == Step::Closer { 1 } else { -1 };
                self.net.camera.closer(steps, self.net.center());
                Some(step)
            }
        };
        // Whoever uses the mouse sees no focus.
        if has_focus {
            self.go(next.map(Action::Net));
        }
    }

    fn show_marked(&mut self) {
        let net = &mut self.net;
        let spots = &net.whole.spots;
        if let Some(spot) = spots.iter().find(|spot| Some(spot.node) == net.marked) {
            let place = net.camera.place(spot.area);
            if net.camera.is_moved() {
                net.camera.show(place);
            }
        }
    }

    pub(crate) fn key_in_net(&mut self, key: Key, layout: Layout) -> Option<Action> {
        let is_picture = self.net.form == Form::Picture && self.net.selected.is_none();
        match key.usage {
            keys::ESCAPE => return Some(Action::Net(Step::Back)),
            keys::TAB => self.move_focus(!key.shift),
            keys::LEFT | keys::RIGHT | keys::UP | keys::DOWN => {
                let direction = match key.usage {
                    keys::LEFT => (-1, 0),
                    keys::RIGHT => (1, 0),
                    keys::UP => (0, -1),
                    _ => (0, 1),
                };
                if is_picture && key.shift {
                    let (right, down) = direction;
                    self.net.camera.drag(-KEY * right, -KEY * down);
                } else {
                    self.go_toward(direction);
                }
            }
            keys::PAGE_UP | keys::PAGE_DOWN if is_picture => {
                let down = if key.usage == keys::PAGE_DOWN { -1 } else { 1 };
                self.net.camera.drag(0, down * self.net.area.height * 3 / 4);
            }
            keys::PAGE_UP | keys::PAGE_DOWN => {
                self.net.scroll.page(key.usage == keys::PAGE_DOWN);
            }
            keys::HOME if is_picture => self.net.camera.show_all(),
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE => return self.enter(),
            _ if is_picture => {
                if let Some(Edit::Insert(letter)) = keyboard::edit(layout, key) {
                    self.letter_in_net(letter);
                }
            }
            _ => {}
        }
        None
    }

    pub(crate) fn letter_in_net(&mut self, letter: char) {
        let center = self.net.center();
        match letter {
            // The same key as the plus, without Shift.
            '+' | '=' => self.net.camera.closer(1, center),
            '-' => self.net.camera.closer(-1, center),
            '0' => self.net.camera.show_all(),
            _ => {}
        }
    }

    /// Goes to the closest one in a direction, rather straight than sideways.
    fn go_toward(&mut self, (right, down): (i32, i32)) {
        let now = self.focus;
        let from = self.stops.iter().find(|stop| Some(stop.action) == now);
        let from = from.map_or(Rect::default(), |stop| stop.area);
        if now.is_none() || from.is_empty() {
            // Into the net and not to the buttons above it.
            let is_in_net = |stop: &&Stop<Action>| stop.area.y >= self.net.area.y;
            let first = self.stops.iter().find(is_in_net).copied();
            return self.go_to_stop(first);
        }
        let middle = |area: Rect| (area.x + area.width / 2, area.y + area.height / 2);
        let start = middle(from);
        let distance = |stop: &Stop<Action>| {
            let (x, y) = middle(stop.area);
            let (across, below) = (x - start.0, y - start.1);
            let along = across * right + below * down;
            let aside = (across * down).abs() + (below * right).abs();
            (along > 0 && Some(stop.action) != now).then_some(along + 3 * aside)
        };
        let stops = self.stops.iter();
        let found = stops.filter_map(|stop| Some((distance(stop)?, *stop)));
        let found = found.min_by_key(|(distance, _)| *distance);
        self.go_to_stop(found.map(|(_, stop)| stop));
    }

    fn go_to_stop(&mut self, stop: Option<Stop<Action>>) {
        if let Some(stop) = stop {
            self.go(Some(stop.action));
            self.net.show(&stop);
        }
    }
}
