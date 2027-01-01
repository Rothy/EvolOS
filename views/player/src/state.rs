//! What the view knows and what a person does in it, without drawing it.

use alloc::{format, string::String, vec::Vec};
use core::mem::{replace, take};
use evolos_actions::Layout;
use evolos_elements::{
    editor::{Edit, Editor},
    field::Limits,
    flow::{Scroll, Stop, is_at_end, next_stop},
    font::Fonts,
    names::same_letters,
    paint::Rect,
    scene::hit_at,
};
use evolos_protocol::{
    Key, MAX_OWN_FILES, OwnFile, OwnFilesEvent, OwnFilesRequest, PLAYABLE, PlayerProblem,
    PlayerRequest, PlayerState, Playing, keys,
};
use evolos_setup::keyboard;

use crate::{
    shown::{found, is_same, sort, title},
    wish::{Wish, wish},
};

/// Letters in the search.
const MAX_SEARCH: usize = 40;
/// With fewer files, a person sees all of them without a search.
const MANY: usize = 12;
/// Milliseconds that one key press jumps.
const SKIP: f64 = 5000.0;
/// News of the player that can still be from before a jump.
const OLD_NEWS: u8 = 3;
/// In percent.
const VOLUME: Limits = Limits {
    least: 0.0,
    most: 100.0,
    step: 5.0,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    Search,
    /// The number of a file.
    Open(u32),
    /// Plays or pauses.
    Toggle,
    Position,
    Volume,
    /// Opens the cells. The program does it.
    ShowCells,
}

/// What the program around the view carries out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Files(OwnFilesRequest),
    Player(PlayerRequest),
    /// In percent. The last one of a movement is also saved.
    Volume {
        volume: u8,
        is_last: bool,
    },
}

/// What everything together sounds like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sound {
    pub has_output: bool,
    pub volume: u8,
    pub is_muted: bool,
}

/// The file that a person opened.
#[derive(Clone, Debug)]
pub(crate) struct Open {
    pub file: OwnFile,
    pub state: PlayerState,
    /// The cell ended with this file.
    pub is_broken: bool,
}

impl Open {
    pub fn has_failed(&self) -> bool {
        self.is_broken || matches!(self.state.playing, Playing::Failed(_))
    }

    pub fn plays(&self) -> bool {
        !self.is_broken && matches!(self.state.playing, Playing::Opens | Playing::Plays)
    }
}

pub struct Player {
    /// The storage is there.
    pub(crate) is_there: bool,
    /// Nobody searches before a person wants music.
    is_wanted: bool,
    pub(crate) is_searching: bool,
    pub(crate) is_all: bool,
    pub(crate) files: Vec<OwnFile>,
    /// They replace the others as soon as all are here.
    coming: Vec<OwnFile>,
    /// Places in `files` that fit the search. `None` after a change.
    pub(crate) shown: Option<Vec<usize>>,
    pub(crate) open: Option<Open>,
    /// Where a person jumped to, until the player is there.
    jumped: Option<(u64, u8)>,
    pub(crate) sound: Option<Sound>,
    /// A slider that a person holds, and its value.
    pub(crate) held: Option<(Action, f64)>,
    orders: Vec<Order>,

    pub(crate) search: Editor,
    pub(crate) focus: Option<Action>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    button: bool,
    pub(crate) hits: Vec<(Rect, Action)>,
    pub(crate) stops: Vec<Stop<Action>>,
    pub(crate) list: Scroll,
}

impl Default for Player {
    fn default() -> Self {
        Player {
            is_there: false,
            is_wanted: false,
            is_searching: false,
            is_all: true,
            files: Vec::new(),
            coming: Vec::new(),
            shown: None,
            open: None,
            jumped: None,
            sound: None,
            held: None,
            orders: Vec::new(),
            search: Editor::new(MAX_SEARCH),
            focus: None,
            hover: None,
            pressed: None,
            button: false,
            hits: Vec::new(),
            stops: Vec::new(),
            list: Scroll::default(),
        }
    }
}

/// What the cells say.
impl Player {
    /// A person wants to see the music.
    pub fn begin(&mut self) {
        if !replace(&mut self.is_wanted, true) && self.is_there {
            self.find();
        }
    }

    fn find(&mut self) {
        self.is_searching = true;
        let endings = PLAYABLE.map(String::from).to_vec();
        self.orders
            .push(Order::Files(OwnFilesRequest::Find(endings)));
    }

    pub fn files_connected(&mut self) {
        self.files_lost();
        self.is_there = true;
        if self.is_wanted {
            self.find();
        }
    }

    /// Without the storage, nothing can be read any more.
    pub fn files_lost(&mut self) {
        self.is_there = false;
        self.is_searching = false;
        self.files.clear();
        self.coming.clear();
        self.shown = None;
        self.put_away();
        self.orders.clear();
    }

    pub fn files_event(&mut self, event: OwnFilesEvent) {
        match event {
            OwnFilesEvent::Begin => {
                self.is_searching = self.is_wanted;
                self.coming.clear();
            }
            OwnFilesEvent::File(file) if self.coming.len() < MAX_OWN_FILES => {
                self.coming.push(file);
            }
            OwnFilesEvent::File(_) => {}
            OwnFilesEvent::End { is_all } => {
                self.is_searching = false;
                self.is_all = is_all;
                self.files = take(&mut self.coming);
                sort(&mut self.files);
                self.shown = None;
            }
        }
    }

    /// A new cell knows nothing, and the one before may have ended with a file.
    pub fn player_connected(&mut self) {
        if let Some(open) = &mut self.open
            && !open.has_failed()
        {
            open.is_broken = true;
        }
        self.jumped = None;
    }

    pub fn player_state(&mut self, state: PlayerState) {
        let Some(open) = &mut self.open else {
            return;
        };
        // It can still speak of the file before.
        if state.file != Some(open.file.number) || open.is_broken {
            return;
        }
        let has_ended = state.playing == Playing::Ended && open.state.playing != Playing::Ended;
        if let Some((_, news)) = &mut self.jumped {
            *news -= 1;
            if *news == 0 {
                self.jumped = None;
            }
        }
        open.state = state;
        if has_ended {
            self.step(true);
        }
    }

    /// What everything together sounds like, `None` while nobody knows.
    pub fn set_sound(&mut self, sound: Option<(bool, u8, bool)>) {
        self.sound = sound.map(|(has_output, volume, is_muted)| Sound {
            has_output,
            volume,
            is_muted,
        });
    }

    /// The player is no part of this EvolOS any more. If it comes back, it starts anew.
    pub fn removed(&mut self) {
        *self = Player {
            is_there: self.is_there,
            sound: self.sound.take(),
            ..Player::default()
        };
    }

    /// Whether it plays or will play in a moment.
    pub fn plays(&self) -> bool {
        self.open.as_ref().is_some_and(Open::plays)
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn take_orders(&mut self) -> Vec<Order> {
        take(&mut self.orders)
    }
}

/// What plays.
impl Player {
    pub(crate) fn has_search(&self) -> bool {
        self.files.len() > MANY || !self.search.is_blank()
    }

    pub(crate) fn places(&mut self) -> Vec<usize> {
        let (files, search) = (&self.files, &self.search);
        let shown = self
            .shown
            .get_or_insert_with(|| found(files, &search.text()));
        shown.clone()
    }

    /// Where the open file is in the list now.
    pub(crate) fn place_of_open(&self) -> Option<usize> {
        let open = self.open.as_ref()?;
        self.files.iter().position(|file| is_same(file, &open.file))
    }

    fn put_away(&mut self) {
        self.open = None;
        self.jumped = None;
        self.held = None;
    }

    fn open(&mut self, place: usize) {
        let Some(file) = self.files.get(place).cloned() else {
            return;
        };
        self.put_away();
        self.orders
            .push(Order::Files(OwnFilesRequest::Open(file.number)));
        self.open = Some(Open {
            file,
            state: PlayerState::default(),
            is_broken: false,
        });
    }

    /// Plays the one beside it in the same folder. False if there is none.
    fn step(&mut self, forward: bool) -> bool {
        let next = self.place_of_open().and_then(|now| {
            let next = if forward {
                now + 1
            } else {
                now.checked_sub(1)?
            };
            let file = self.files.get(next)?;
            (file.folder == self.files[now].folder).then_some(next)
        });
        if let Some(next) = next {
            self.open(next);
        }
        next.is_some()
    }

    fn toggle(&mut self) {
        let Some(open) = &self.open else {
            return;
        };
        if open.has_failed() {
            if let Some(place) = self.place_of_open() {
                self.open(place);
            }
            return;
        }
        let request = if open.plays() {
            PlayerRequest::Pause
        } else {
            PlayerRequest::Play
        };
        self.orders.push(Order::Player(request));
    }

    /// Whether the button does something.
    pub(crate) fn may_toggle(&self) -> bool {
        let Some(open) = &self.open else {
            return false;
        };
        match open.state.playing {
            _ if open.has_failed() => self.place_of_open().is_some(),
            playing => playing != Playing::Opens,
        }
    }

    pub(crate) fn length(&self) -> Option<u64> {
        let open = self.open.as_ref().filter(|open| !open.has_failed())?;
        open.state.length.filter(|&length| length > 0)
    }

    /// In milliseconds, also while somebody moves the slider.
    pub(crate) fn position(&self) -> u64 {
        if let Some((Action::Position, value)) = self.held {
            return value as u64;
        }
        let heard = || self.open.as_ref().map_or(0, |open| open.state.position);
        self.jumped.map_or_else(heard, |(to, _)| to)
    }

    pub(crate) fn volume(&self) -> u8 {
        match self.held {
            Some((Action::Volume, value)) => value as u8,
            _ => self.sound.map_or(0, |sound| sound.volume),
        }
    }

    pub(crate) fn limits(&self, step: f64) -> Limits {
        Limits {
            least: 0.0,
            most: self.length().unwrap_or(0) as f64,
            step,
        }
    }

    fn jump(&mut self, to: u64) {
        if let Some(length) = self.length() {
            let to = to.min(length);
            self.jumped = Some((to, OLD_NEWS));
            self.orders.push(Order::Player(PlayerRequest::Jump(to)));
        }
    }

    fn set_volume(&mut self, volume: u8, is_last: bool) {
        if let Some(sound) = &mut self.sound {
            (sound.volume, sound.is_muted) = (volume, false);
            self.orders.push(Order::Volume { volume, is_last });
        }
    }

    /// What a person wrote. Returns what to tell if it cannot be done.
    pub fn follow(&mut self, wish: &Wish) -> Result<(), &'static str> {
        let nothing = Err("Open some music first.");
        let has_length = self.length().is_some();
        match *wish {
            Wish::Show => {}
            Wish::Play(ref name) => {
                let place = found(&self.files, name).first().copied();
                self.open(place.ok_or("There is no music with this name.")?);
            }
            Wish::Pause if self.open.is_none() => return nothing,
            Wish::Pause if self.plays() => self.toggle(),
            Wish::Pause => {}
            Wish::GoOn if self.open.is_none() => return nothing,
            Wish::GoOn if self.plays() => {}
            Wish::GoOn => self.toggle(),
            Wish::Next | Wish::Previous if self.open.is_none() => return nothing,
            Wish::Next if !self.step(true) => {
                return Err("This was the last one in its folder.");
            }
            Wish::Previous if !self.step(false) => {
                return Err("This is the first one in its folder.");
            }
            Wish::Next | Wish::Previous => {}
            Wish::Jump(_) | Wish::Skip(_) if self.open.is_none() => return nothing,
            Wish::Jump(_) | Wish::Skip(_) if !has_length => {
                return Err("EvolOS cannot jump in this music.");
            }
            Wish::Jump(to) => self.jump(to),
            Wish::Skip(by) => self.jump(self.position().saturating_add_signed(by)),
        }
        Ok(())
    }

    /// Where this time is in the open music, in milliseconds.
    pub fn time_called(&self, name: &str) -> Result<u64, &'static str> {
        if self.open.is_none() {
            return Err("Open some music first.");
        }
        let to = match wish(&format!("jump to {name}"), true) {
            Some(Wish::Jump(to)) => to,
            _ => return Err("Say the time as minutes and seconds, such as 1:30."),
        };
        match self.length() {
            None => Err("EvolOS cannot jump in this music."),
            Some(length) if to > length => Err("This music is shorter."),
            Some(_) => Ok(to),
        }
    }

    /// Whether the list of the music is here. The first time, it has to be looked for.
    pub fn knows_files(&self) -> bool {
        self.is_wanted && !self.is_searching
    }

    /// The number and the title of the music with this name, or else with these words.
    pub fn called(&self, name: &str) -> Option<(u32, String)> {
        if name.trim().is_empty() {
            return None;
        }
        let fits = |file: &&OwnFile| same_letters(title(file), name.trim()).is_eq();
        let exact = self.files.iter().find(fits);
        let file = exact.or_else(|| self.files.get(*found(&self.files, name).first()?))?;
        Some((file.number, title(file).into()))
    }

    /// Plays the music with this number. False if it is gone.
    pub fn play(&mut self, number: u32) -> bool {
        let place = self.files.iter().position(|file| file.number == number);
        if let Some(place) = place {
            self.open(place);
        }
        place.is_some()
    }

    /// Whether some music has all these words in its name.
    pub fn has(&self, name: &str) -> bool {
        !name.trim().is_empty() && !found(&self.files, name).is_empty()
    }

    /// The name of what is open.
    pub fn name(&self) -> Option<&str> {
        let open = self.open.as_ref()?;
        let own = Some(open.state.title.as_str()).filter(|title| !title.is_empty());
        Some(own.unwrap_or(title(&open.file)))
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        let open = self.open.as_ref()?;
        match open.state.playing {
            _ if open.is_broken => {
                Some("The player ended with this file and started again. Everything else goes on.")
            }
            Playing::Failed(PlayerProblem::Unreadable) => Some(
                "EvolOS cannot read this file any more. Check whether the stick is plugged in.",
            ),
            Playing::Failed(PlayerProblem::Unknown) => {
                Some("This file is damaged, or EvolOS does not understand it.")
            }
            _ => None,
        }
    }
}

/// What a person does.
impl Player {
    /// `Close` and `ShowCells` are up to the program around it.
    pub fn act(&mut self, action: Action) {
        match action {
            Action::Open(number) => {
                let place = self.files.iter().position(|file| file.number == number);
                match place {
                    // Another click on it does not begin again.
                    Some(place)
                        if self.place_of_open() == Some(place)
                            && !self.open.as_ref().is_some_and(Open::has_failed) =>
                    {
                        self.toggle();
                    }
                    Some(place) => self.open(place),
                    None => {}
                }
            }
            Action::Toggle => self.toggle(),
            Action::Search => self.focus = Some(action),
            Action::Close | Action::Position | Action::Volume | Action::ShowCells => {}
        }
    }

    pub fn wheel(&mut self, steps: i32) {
        self.list.wheel(steps);
    }

    pub fn point(&mut self, fonts: &mut Fonts, place: (i32, i32), button: bool) -> Option<Action> {
        let hit = hit_at(&self.hits, place);
        self.hover = hit;
        let was_pressed = replace(&mut self.button, button);
        if button && !was_pressed {
            self.pressed = hit;
        }
        if place.0 < 0 {
            // Something above the view ended the click.
            self.held = None;
        } else if button {
            self.hold(place.0);
        } else if let Some((slider, value)) = self.held.take() {
            self.let_go(slider, value);
        }
        if button || !was_pressed {
            return None;
        }
        let action = self.pressed.take().filter(|&action| hit == Some(action))?;
        self.focus = None;
        match action {
            Action::Search => {
                self.focus = Some(action);
                self.search.point(fonts, place);
                None
            }
            Action::Position | Action::Volume => None,
            _ => Some(action),
        }
    }

    /// Follows the pointer with the slider below which it was pressed.
    fn hold(&mut self, x: i32) {
        let limits = match self.pressed {
            Some(Action::Position) => self.limits(1000.0),
            Some(Action::Volume) => VOLUME,
            _ => return,
        };
        let Some(slider) = self.pressed else {
            return;
        };
        let Some(&(area, _)) = self.hits.iter().rfind(|(_, action)| *action == slider) else {
            return;
        };
        let value = limits.at(area, x);
        let has_moved = self.held != Some((slider, value));
        self.held = Some((slider, value));
        if has_moved && slider == Action::Volume {
            self.set_volume(value as u8, false);
        }
    }

    fn let_go(&mut self, slider: Action, value: f64) {
        match slider {
            Action::Position => self.jump(value as u64),
            _ => self.set_volume(value as u8, true),
        }
    }

    pub fn key(&mut self, fonts: &mut Fonts, key: Key, layout: Layout) -> Option<Action> {
        let writes = self.focus == Some(Action::Search);
        let slides = matches!(self.focus, Some(Action::Position | Action::Volume));
        match key.usage {
            keys::ESCAPE => return Some(Action::Close),
            keys::TAB => self.move_focus(!key.shift),
            keys::PAGE_UP | keys::PAGE_DOWN => self.list.page(key.usage == keys::PAGE_DOWN),
            keys::UP | keys::DOWN => self.move_in_list(key.usage == keys::DOWN),
            // From the search to what it found.
            keys::ENTER | keys::KEYPAD_ENTER if writes => self.move_in_list(true),
            keys::LEFT | keys::RIGHT | keys::HOME | keys::END if slides => {
                if let Some(edit) = Edit::of(key, None) {
                    self.slide(edit);
                }
            }
            keys::LEFT | keys::RIGHT if !writes => self.move_focus(key.usage == keys::RIGHT),
            keys::SPACE if self.focus.is_none() && self.open.is_some() => {
                return Some(Action::Toggle);
            }
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE if !writes => return self.focus,
            _ => {
                if let Some(edit) = keyboard::edit(layout, key) {
                    self.edit(fonts, edit);
                }
            }
        }
        None
    }

    fn slide(&mut self, edit: Edit) {
        if self.focus == Some(Action::Volume) {
            let volume = VOLUME.edit(self.volume().into(), edit);
            self.set_volume(volume as u8, true);
        } else {
            let to = self.limits(SKIP).edit(self.position() as f64, edit);
            self.jump(to as u64);
        }
    }

    /// Whoever just begins to write means the search.
    fn edit(&mut self, fonts: &mut Fonts, edit: Edit) {
        let writes = self.focus == Some(Action::Search);
        let begins = matches!(edit, Edit::Insert(_)) && self.has_search();
        if !writes && !begins {
            return;
        }
        self.focus = Some(Action::Search);
        self.search.edit(fonts, edit);
        self.shown = None;
        self.list = Scroll::default();
    }

    /// Whether the Tab key would leave the view.
    pub fn is_at_end(&self, forward: bool) -> bool {
        is_at_end(&self.stops, self.focus, forward)
    }

    /// Something around the view has the focus now.
    pub fn leave_focus(&mut self) {
        self.focus = None;
    }

    pub fn move_focus(&mut self, forward: bool) {
        if let Some(stop) = next_stop(&self.stops, self.focus, forward) {
            self.focus = Some(stop.action);
            self.list.show(&stop);
        }
    }

    /// Only the files, not what is around them.
    fn move_in_list(&mut self, forward: bool) {
        let is_file = |stop: &&Stop<Action>| matches!(stop.action, Action::Open(_));
        let files: Vec<Stop<Action>> = self.stops.iter().filter(is_file).copied().collect();
        if !files.is_empty() && !is_at_end(&files, self.focus, forward) {
            let stop = next_stop(&files, self.focus, forward);
            if let Some(stop) = stop {
                self.focus = Some(stop.action);
                self.list.show(&stop);
            }
        }
    }
}
