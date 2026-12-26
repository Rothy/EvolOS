//! What Setup knows and does, without drawing it.

use alloc::{string::String, vec::Vec};
use core::ops::Range;
use evolos_actions::{Call, Layout, RemoteComputer};
use evolos_elements::{
    editor::{Edit, Editor},
    flow::{Scroll, Stop, next_stop},
    font::Fonts,
    paint::Rect,
};
use evolos_protocol::{
    Addressing, Computer, DiskInfo, FetchEvent, FetchRequest, Key, KeysEvent, KeysRequest,
    KeysState, LibraryEvent, LibraryRequest, MAX_PASSPHRASE, ModelOffer, ModelState, ModelsEvent,
    NetworkRequest, NetworkStage, NetworkState, RemoteModel, Saving, SettingsEvent, TextJoin,
    TimeRequest, keys,
};
use evolos_zones::{ZONES, Zone, search};

use crate::{
    Action, Consents, Effect, Field, Section,
    clock::Clock,
    disks, keyboard,
    keys::Keys,
    library::{Library, is_unusable},
    models::Models,
    network::{self, Probe},
    settings::{Setting, Settings},
};

/// Zones below the field before somebody asks for all.
pub(crate) const FEW_ZONES: usize = 5;

/// In letters. Each has at most four bytes.
const LONGEST_PASSPHRASE: usize = 200;
const _: () = assert!(LONGEST_PASSPHRASE * 4 <= MAX_PASSPHRASE);

/// Asked on a card above everything else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Question {
    /// Whether to load the model with this id.
    Load(String),
    /// Whether a chat may go to the computer or the provider of this model.
    UseModel(usize),
}

pub struct Setup {
    pub layout: Layout,
    pub computer: Computer,
    /// The report about this PC, once it is there.
    pub(crate) hardware: Option<String>,
    hardware_parts: TextJoin,
    pub(crate) is_hardware_saved: bool,
    pub network: Option<NetworkState>,
    /// What the user chose. A new network cell has to be told.
    addressing: Option<Addressing>,
    can_fetch: bool,
    pub(crate) probe: Option<Probe>,
    /// Number of the last probe.
    probes: u32,
    pub models: Models,
    pub(crate) keys: Keys,
    pub(crate) library: Library,
    /// Happens once, so that nobody is overruled who chooses again.
    has_gone_back: bool,
    pub(crate) disks: Vec<DiskInfo>,
    pub clock: Clock,
    settings: Settings,
    pub consents: Consents,
    /// The user was done with Setup, now or before an earlier start.
    pub is_finished: bool,
    /// The stick does not take what was chosen.
    pub cannot_save: bool,

    pub(crate) section: Section,
    pub(crate) question: Option<Question>,
    /// Id of the model in the list with its details.
    pub(crate) shown: Option<String>,
    pub(crate) shows_all_zones: bool,
    /// What was written is no computer in the network.
    pub(crate) is_computer_wrong: bool,
    pub(crate) trial: Editor,
    pub(crate) zone_search: Editor,
    pub(crate) remote: Editor,
    pub(crate) passphrase: Editor,

    pub(crate) focus: Option<Action>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    pointer: (i32, i32),
    button: bool,
    pub(crate) hits: Vec<(Rect, Action)>,
    pub(crate) stops: Vec<Stop<Action>>,
    /// Those of them that belong to the open section.
    pub(crate) inside: Range<usize>,
    /// The focus goes into the open section as soon as it is drawn.
    pub(crate) enters: bool,
    /// The open section moves to the top as soon as it is drawn.
    pub(crate) jumps: bool,
    /// Somebody waits for the models in the network and has not touched
    /// anything since.
    pub(crate) awaits_models: bool,
    /// How far its beginning is from the top of what scrolls.
    pub(crate) open_at: i32,
    /// Where the models on other computers begin on the screen.
    pub(crate) others_at: i32,
    /// The keys move to the top as soon as they are drawn.
    pub(crate) seeks_keys: bool,
    /// Where the models in the cloud begin on the screen.
    pub(crate) cloud_at: i32,
    pub(crate) scroll: Scroll,
    /// Of the sections beside the open one.
    pub(crate) overview: Scroll,
    pub(crate) dialog: Scroll,

    effects: Vec<Effect>,
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            layout: Layout::default(),
            computer: Computer::default(),
            hardware: None,
            hardware_parts: TextJoin::default(),
            is_hardware_saved: false,
            network: None,
            addressing: None,
            can_fetch: false,
            probe: None,
            probes: 0,
            models: Models::default(),
            keys: Keys::default(),
            library: Library::default(),
            has_gone_back: false,
            disks: Vec::new(),
            clock: Clock::default(),
            settings: Settings::default(),
            consents: Consents::default(),
            is_finished: false,
            cannot_save: false,
            section: Section::Keyboard,
            question: None,
            shown: None,
            shows_all_zones: false,
            is_computer_wrong: false,
            trial: Editor::line(80),
            zone_search: Editor::line(40),
            remote: Editor::line(40),
            passphrase: Editor::secret(LONGEST_PASSPHRASE),
            focus: None,
            hover: None,
            pressed: None,
            pointer: (-1, -1),
            button: false,
            hits: Vec::new(),
            stops: Vec::new(),
            inside: 0..0,
            enters: false,
            jumps: false,
            awaits_models: false,
            open_at: 0,
            others_at: 0,
            seeks_keys: false,
            cloud_at: 0,
            scroll: Scroll::default(),
            overview: Scroll::default(),
            dialog: Scroll::default(),
            effects: Vec::new(),
        }
    }
}

/// What the other cells say.
impl Setup {
    pub fn take_effects(&mut self) -> Vec<Effect> {
        core::mem::take(&mut self.effects)
    }

    pub fn hardware(&mut self, text: &str, last: bool) {
        if let Some(report) = self.hardware_parts.add(text, last) {
            self.hardware = Some(report);
        }
    }

    pub fn network_connected(&mut self) {
        if let Some(addressing) = self.addressing {
            self.ask_network(NetworkRequest::Set(addressing));
        }
        self.effects.extend(self.models.network_connected());
    }

    pub fn network_lost(&mut self) {
        self.network = None;
        self.models.network_lost();
    }

    pub fn models_connected(&mut self) {
        self.effects.extend(self.models.connected());
    }

    pub fn models_lost(&mut self) {
        self.models.lost();
    }

    pub fn models(&mut self, event: ModelsEvent) {
        self.models.event(event);
    }

    pub fn keys_lost(&mut self) {
        self.keys = Keys::default();
        self.opened(Vec::new());
    }

    pub fn keys(&mut self, event: KeysEvent) {
        let is_tried = self.keys.event(&event);
        if let KeysEvent::Models(models) = event {
            self.opened(models);
        }
        if is_tried && self.section == Section::Model && self.question.is_none() {
            let found = self.models.in_the_cloud();
            self.focus = match (self.keys.state, found.first()) {
                (KeysState::Locked, _) => Some(Action::Write(Field::Passphrase)),
                (_, Some(&(index, _))) => Some(Action::UseModel(index)),
                _ => None,
            };
        }
    }

    fn opened(&mut self, models: Vec<RemoteModel>) {
        if self.models.opened(models) {
            // The numbers of the models mean others now.
            self.leave();
            self.forget_model();
        }
    }

    /// A question about a model that may have another number now.
    fn forget_model(&mut self) {
        if matches!(self.question, Some(Question::UseModel(_))) {
            self.question = None;
        }
    }

    /// The model that should answer, if only the passphrase is missing.
    pub fn locked_model(&self) -> Option<&RemoteModel> {
        let model = self.models.waits_for_key()?;
        (self.keys.state == KeysState::Locked).then_some(model)
    }

    pub fn fetcher_connected(&mut self) {
        self.can_fetch = true;
        self.probe = None;
    }

    pub fn fetcher_lost(&mut self) {
        self.can_fetch = false;
        self.probe = None;
    }

    pub fn fetched(&mut self, event: FetchEvent) {
        if self.probe != Some(Probe::Running) {
            return;
        }
        match event {
            FetchEvent::Found { id, .. } if id == self.probes => {
                self.probe = Some(Probe::Reached);
                self.effects.push(Effect::Fetch(FetchRequest::Stop));
            }
            FetchEvent::Failed { id, problem } if id == self.probes => {
                self.probe = Some(Probe::Failed(problem));
            }
            _ => {}
        }
    }

    /// Whether the fetcher works for Setup.
    pub fn is_fetching(&self) -> bool {
        self.probe == Some(Probe::Running)
    }

    pub fn library(&mut self, event: LibraryEvent) {
        let is_same = |old: &[ModelOffer], new: &[ModelOffer]| {
            let (old, new) = (old.iter(), new.iter());
            old.map(|offer| &offer.id).eq(new.map(|offer| &offer.id))
        };
        let before = self.library.offers().to_vec();
        self.library.event(event);
        if !is_same(&before, self.library.offers()) {
            // The numbers of the models mean others now.
            self.leave();
        }
        if let Some(Question::Load(id)) = &self.question
            && self
                .library
                .get(id)
                .is_none_or(|offer| !self.can_load(offer))
        {
            self.question = None;
        }
    }

    /// The model of this PC was loaded but cannot run, and would not run after
    /// the next start either. The one that came with EvolOS can.
    pub fn own_model_refused(&mut self) {
        let is_replaced = self.library.running().is_none() || self.library.next().is_some();
        if self.has_gone_back || is_replaced {
            return;
        }
        if let Some((_, included)) = self.library.included() {
            let id = included.id.clone();
            self.has_gone_back = true;
            self.ask_library(LibraryRequest::Use { id });
        }
    }

    /// Names of the model with which this PC started, and of the one that
    /// takes over with the next start.
    pub fn successor(&self) -> Option<(&str, &str)> {
        let (running, next) = (self.library.running()?, self.library.next()?);
        Some((&running.name, &next.name))
    }

    /// The program that keeps the models is gone, and with it the list.
    pub fn library_lost(&mut self) {
        self.library = Library::default();
        if matches!(self.question, Some(Question::Load(_))) {
            self.question = None;
        }
        self.leave();
    }

    pub fn settings_connected(&mut self) {
        self.is_hardware_saved = false;
        self.disks.clear();
        self.effects.extend(self.settings.connected());
    }

    pub fn settings(&mut self, event: SettingsEvent) {
        let (name, value) = match event {
            SettingsEvent::Value { name, value } => (name, value),
            SettingsEvent::Saving(saving) => {
                self.cannot_save = saving == Saving::Fails;
                return;
            }
            SettingsEvent::ReportSaved(is_saved) => {
                self.is_hardware_saved = is_saved;
                return;
            }
            SettingsEvent::Disk(disk) => return disks::found(&mut self.disks, disk),
            SettingsEvent::DiskGone { number } => {
                return self.disks.retain(|disk| disk.number != number);
            }
            SettingsEvent::AllSent => return,
        };
        match self.settings.read(&name, &value) {
            Some(Setting::Keyboard(layout)) => self.layout = layout,
            Some(Setting::Address(addressing)) => self.use_addressing(addressing),
            Some(Setting::Model(model)) => self.effects.extend(self.models.restore(model)),
            Some(Setting::Zone(zone)) => self.clock.zone = zone,
            Some(Setting::Finished) => self.is_finished = true,
            Some(Setting::Share(part, consent)) => self.consents.set(part, consent),
            None => {}
        }
    }
}

/// What happens here.
impl Setup {
    pub fn open(&mut self, section: Section) {
        self.section = section;
        self.question = None;
        self.shown = None;
        self.shows_all_zones = false;
        self.scroll = Scroll::default();
        self.jumps = section != Section::Keyboard;
        self.awaits_models = false;
        self.seeks_keys = false;
        self.passphrase.clear();
        self.leave();
        self.button = false;
        self.focus = Some(if self.is_finished {
            Action::Open(section)
        } else {
            Action::Finish
        });
    }

    /// Goes to the first model in the network as soon as one is found.
    pub fn open_search(&mut self) {
        self.open(Section::Model);
        self.awaits_models = true;
    }

    /// Goes to the field for the passphrase.
    pub fn open_keys(&mut self) {
        self.open(Section::Model);
        self.seeks_keys = true;
        self.focus = Some(Action::Write(Field::Passphrase));
    }

    pub fn section(&self) -> Section {
        self.section
    }

    /// Shows the zones that fit to what somebody wrote.
    pub fn open_zones(&mut self, typed: &str) {
        self.open(Section::Zone);
        self.zone_search.clear();
        typed
            .chars()
            .for_each(|letter| self.zone_search.insert(letter));
        self.focus = Some(Action::Write(Field::Zone));
    }

    /// Nothing is chosen any more.
    fn leave(&mut self) {
        self.focus = None;
        self.hover = None;
        self.pressed = None;
        self.hits.clear();
        self.stops.clear();
    }

    pub fn set_zone(&mut self, zone: &'static Zone) {
        self.clock.zone = zone;
        self.effects.extend(self.settings.zone(zone));
    }

    /// Does what belongs to Setup, whoever asked for it. The rest is for the
    /// program around it.
    pub fn run(&mut self, call: Call) {
        match call {
            Call::SetKeyboard(layout) => {
                self.layout = layout;
                self.effects.extend(self.settings.keyboard(layout));
            }
            Call::SetTimeZone(Some(zone)) => self.set_zone(zone),
            Call::CheckNetwork => self.check_network(),
            Call::SetAddress(addressing) => {
                self.use_addressing(addressing);
                self.effects.extend(self.settings.address(addressing));
            }
            Call::FindModels(computer) if self.models.is_connected => {
                self.forget_model();
                self.effects.extend(self.models.find(computer));
            }
            Call::SetTimeZone(None)
            | Call::FindModels(_)
            | Call::OpenSettings
            | Call::ShowHardware
            | Call::MakeTool
            | Call::Restart
            | Call::ShutDown => {}
        }
    }

    fn save_models(&mut self) {
        let models = self.models.list();
        self.effects.extend(self.settings.models(models));
    }

    fn ask_network(&mut self, request: NetworkRequest) {
        self.effects.push(Effect::Network(request));
    }

    fn use_addressing(&mut self, addressing: Addressing) {
        self.addressing = Some(addressing);
        self.ask_network(NetworkRequest::Set(addressing));
    }

    pub fn check_network(&mut self) {
        self.ask_network(NetworkRequest::Check);
        if self.can_fetch {
            self.probes = self.probes.wrapping_add(1);
            self.probe = Some(Probe::Running);
            self.effects.push(Effect::Fetch(FetchRequest::Get {
                id: self.probes,
                address: network::PROBE.into(),
            }));
        }
    }

    /// Without a working driver there is nothing to check.
    pub(crate) fn can_check(&self) -> bool {
        let state = self.network.as_ref();
        state.is_some_and(|state| state.hardware_address.is_some())
    }

    /// Without an address there is nobody to find.
    pub(crate) fn can_find(&self) -> bool {
        self.has_address() && self.models.is_connected && !self.models.is_busy()
    }

    pub(crate) fn has_address(&self) -> bool {
        let state = self.network.as_ref();
        state.is_some_and(|state| state.address.is_some())
    }

    pub fn is_online(&self) -> bool {
        let state = self.network.as_ref();
        state.is_some_and(|state| state.stage == NetworkStage::Online)
    }

    /// Too little is only known if this PC said how much it has.
    pub(crate) fn has_memory(&self, offer: &ModelOffer) -> bool {
        let memory = self.computer.memory_mib;
        memory == 0 || offer.memory_mib <= memory
    }

    pub(crate) fn can_load(&self, offer: &ModelOffer) -> bool {
        use ModelState::{Failed, Offered, Outdated};
        matches!(offer.state, Offered | Failed(_) | Outdated { .. })
            && !is_unusable(offer.state)
            && self.has_memory(offer)
            && self.is_online()
            && self.library.has_room(offer)
            && !self.library.is_loading()
    }

    pub(crate) fn found_zones(&self) -> Vec<&'static Zone> {
        if self.zone_search.is_blank() && !self.shows_all_zones {
            return Vec::new();
        }
        search(&self.zone_search.text())
    }

    fn ask(&mut self, question: Question) {
        self.question = Some(question);
        self.dialog = Scroll::default();
        self.focus = Some(Action::Cancel);
    }

    /// What `Finish`, `Close` and `Run` mean beyond this view is up to the
    /// program around it.
    pub fn act(&mut self, action: Action) {
        let offer = |place: usize| self.library.offers().get(place);
        let id = |place| offer(place).map(|offer| offer.id.clone());
        match action {
            Action::Open(section) => {
                if self.section != section {
                    self.section = section;
                    self.jumps = true;
                }
            }
            Action::Finish if self.is_finished => {}
            Action::Finish => {
                self.is_finished = true;
                self.effects.extend(self.settings.finished());
            }
            Action::Close | Action::Run(_) => {}
            Action::Write(_) => self.focus = Some(action),
            Action::Zone(place) => {
                if let Some(zone) = ZONES.get(place) {
                    self.set_zone(zone);
                    self.zone_search.clear();
                    self.shows_all_zones = false;
                    self.jumps = true;
                }
            }
            Action::AllZones => self.shows_all_zones = true,
            Action::CheckTime => {
                self.clock.check();
                self.effects.push(Effect::Time(TimeRequest::Check));
            }
            Action::Show(place) => {
                let id = id(place);
                self.shown = if self.shown == id { None } else { id };
            }
            Action::Load(place) => {
                let offer = offer(place).filter(|offer| self.can_load(offer));
                if let Some(offer) = offer {
                    self.ask(Question::Load(offer.id.clone()));
                }
            }
            Action::Recommended => {
                let recommended = self.library.recommended(self.computer.memory_mib);
                let Some((id, state)) = recommended.map(|offer| (offer.id.clone(), offer.state))
                else {
                    return;
                };
                let offers = self.library.offers();
                let place = offers.iter().position(|offer| offer.id == id);
                match (place, state) {
                    (Some(place), ModelState::Offered) => self.act(Action::Load(place)),
                    (Some(place), ModelState::OnStick) => self.act(Action::Next(place)),
                    _ => {}
                }
            }
            Action::StopLoading => self.ask_library(LibraryRequest::Stop),
            Action::Share(part, consent) => {
                self.consents.set(part, consent);
                self.effects.extend(self.settings.share(part, consent));
            }
            Action::Next(place) => {
                if let Some(id) = id(place) {
                    self.ask_library(LibraryRequest::Use { id });
                }
            }
            Action::Remove(place) => {
                if let Some(id) = id(place) {
                    self.ask_library(LibraryRequest::Remove { id });
                }
            }
            Action::UseModel(index) if self.models.needs_consent(index) => {
                self.ask(Question::UseModel(index));
            }
            Action::UseModel(index) => self.use_model(index),
            Action::RemoveModel(index) => {
                self.effects.extend(self.models.remove(index));
                self.save_models();
            }
            Action::UseThisPc => {
                self.effects.extend(self.models.only_this_pc());
                self.save_models();
            }
            // `submitted` turns it into a call.
            Action::FindOnComputer => {}
            Action::Unlock if self.can_unlock() => {
                let passphrase = self.passphrase.text();
                self.passphrase.clear();
                self.keys.is_opening = true;
                self.keys.is_wrong = false;
                self.effects
                    .push(Effect::Keys(KeysRequest::Open(passphrase)));
            }
            Action::Unlock => {}
            Action::CheckNetwork => self.check_network(),
            Action::Agree => {
                self.focus = None;
                match self.question.take() {
                    Some(Question::Load(id)) => {
                        self.shown = Some(id.clone());
                        self.ask_library(LibraryRequest::Get { id });
                    }
                    Some(Question::UseModel(index)) => self.use_model(index),
                    None => {}
                }
            }
            Action::Cancel => {
                self.question = None;
                self.focus = None;
            }
        }
    }

    pub(crate) fn can_unlock(&self) -> bool {
        let is_ready = self.keys.state == KeysState::Locked && !self.keys.is_opening;
        is_ready && !self.passphrase.letters().is_empty()
    }

    fn use_model(&mut self, index: usize) {
        self.effects.extend(self.models.choose(index));
        self.save_models();
    }

    fn ask_library(&mut self, request: LibraryRequest) {
        self.effects.push(Effect::Library(request));
    }
}

/// What the user does. The program around it carries out what these return.
impl Setup {
    fn editor(&mut self, field: Field) -> &mut Editor {
        match field {
            Field::Try => &mut self.trial,
            Field::Zone => &mut self.zone_search,
            Field::Computer => &mut self.remote,
            Field::Passphrase => &mut self.passphrase,
        }
    }

    /// What Enter does in a field.
    fn submitted(&mut self, field: Field) -> Option<Action> {
        match field {
            Field::Try => None,
            Field::Passphrase => self.can_unlock().then_some(Action::Unlock),
            Field::Zone if self.zone_search.is_blank() => None,
            Field::Zone => self.found_zones().first().map(|zone| zone_action(zone)),
            Field::Computer => {
                let computer = self.remote.text().parse::<RemoteComputer>().ok();
                self.is_computer_wrong = computer.is_none();
                let computer = computer.filter(|_| self.can_find())?;
                Some(Action::Run(Call::FindModels(Some(computer))))
            }
        }
    }

    pub fn wheel(&mut self, steps: i32) {
        self.awaits_models = false;
        let scroll = if self.question.is_some() {
            &mut self.dialog
        } else if self.overview.area.contains(self.pointer) {
            &mut self.overview
        } else {
            &mut self.scroll
        };
        scroll.wheel(steps);
    }

    pub fn point(&mut self, fonts: &mut Fonts, place: (i32, i32), button: bool) -> Option<Action> {
        self.pointer = place;
        let mut hits = self.hits.iter().rev();
        let hit = hits.find(|(area, _)| area.contains(place));
        let hit = hit.map(|&(_, action)| action);
        self.hover = hit;
        let was_pressed = core::mem::replace(&mut self.button, button);
        if button && !was_pressed {
            self.awaits_models = false;
            self.pressed = hit;
        }
        if button || !was_pressed {
            return None;
        }
        let action = self.pressed.take().filter(|&action| hit == Some(action))?;
        self.focus = None;
        match action {
            Action::Write(field) => {
                self.focus = Some(action);
                self.editor(field).point(fonts, place);
                None
            }
            Action::FindOnComputer => self.submitted(Field::Computer),
            _ => Some(action),
        }
    }

    pub fn key(&mut self, fonts: &mut Fonts, key: Key) -> Option<Action> {
        self.awaits_models = false;
        let field = match self.focus {
            Some(Action::Write(field)) => Some(field),
            _ => None,
        };
        match key.usage {
            keys::ESCAPE if self.question.is_some() => return Some(Action::Cancel),
            keys::ESCAPE => return Some(Action::Close),
            keys::TAB => self.move_focus(!key.shift),
            keys::PAGE_UP | keys::PAGE_DOWN => {
                let scroll = if self.question.is_some() {
                    &mut self.dialog
                } else {
                    &mut self.scroll
                };
                scroll.page(key.usage == keys::PAGE_DOWN);
            }
            keys::UP | keys::DOWN => match self.focus {
                Some(Action::Open(section)) if self.question.is_none() => {
                    return self.beside(section, key.usage == keys::DOWN);
                }
                _ => self.move_focus(key.usage == keys::DOWN),
            },
            keys::ENTER | keys::KEYPAD_ENTER if field.is_some() => {
                return field.and_then(|field| self.submitted(field));
            }
            keys::LEFT | keys::RIGHT if field.is_none() => {
                let forward = key.usage == keys::RIGHT;
                match self.focus {
                    Some(action @ Action::Open(_)) => {
                        self.enters = forward;
                        return forward.then_some(action);
                    }
                    _ => self.move_focus(forward),
                }
            }
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE if field.is_none() => {
                return match self.focus? {
                    Action::FindOnComputer => self.submitted(Field::Computer),
                    action => {
                        self.enters = matches!(action, Action::Open(_));
                        Some(action)
                    }
                };
            }
            _ if self.question.is_none() => self.write(fonts, key),
            _ => {}
        }
        None
    }

    /// The section above or below, with the focus on it.
    fn beside(&mut self, section: Section, down: bool) -> Option<Action> {
        let place = Section::ALL.iter().position(|&one| one == section)?;
        let next = if down {
            place + 1
        } else {
            place.checked_sub(1)?
        };
        let action = Action::Open(*Section::ALL.get(next)?);
        self.focus = Some(action);
        Some(action)
    }

    fn write(&mut self, fonts: &mut Fonts, key: Key) {
        let Some(edit) = keyboard::edit(self.layout, key) else {
            return;
        };
        let field = match (self.focus, self.section) {
            (Some(Action::Write(field)), _) => field,
            // Whoever just begins to write means the field of the section.
            (_, Section::Keyboard) if matches!(edit, Edit::Insert(_)) => Field::Try,
            (_, Section::Zone) if matches!(edit, Edit::Insert(_)) => Field::Zone,
            _ => return,
        };
        self.focus = Some(Action::Write(field));
        self.editor(field).edit(fonts, edit);
        match field {
            Field::Zone => self.shows_all_zones = false,
            Field::Computer => self.is_computer_wrong = false,
            Field::Passphrase => self.keys.is_wrong = false,
            Field::Try => {}
        }
    }

    fn move_focus(&mut self, forward: bool) {
        if let Some(stop) = next_stop(&self.stops, self.focus, forward) {
            self.focus = Some(stop.action);
            self.show(&stop);
        }
    }

    pub(crate) fn show(&mut self, stop: &Stop<Action>) {
        for scroll in [&mut self.scroll, &mut self.overview, &mut self.dialog] {
            scroll.show(stop);
        }
    }
}

pub(crate) fn zone_action(zone: &Zone) -> Action {
    let place = ZONES.iter().position(|one| one.name == zone.name);
    Action::Zone(place.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Consent, Known, OwnModel, Part, Section,
        clock::tests::{CHRISTMAS_EVE, time},
        disks::tests::disk,
        hardware::tests::REPORT,
        library::tests::{events, offer, three},
        models::tests::{cloud, model},
        network::{self, tests::online},
    };
    use alloc::{format, vec, vec::Vec};
    use evolos_protocol::{
        Cloud, DiskContent, FetchProblem, KeyFileFault, LibraryProblem, ModelsRequest,
        SettingsRequest, TimeSource,
    };

    const SERVER: &str = "192.168.1.30:11434";
    const SIZES: [(i32, i32); 6] = [
        (1920, 1080),
        (1024, 768),
        (800, 600),
        (320, 200),
        (1, 1),
        (0, 0),
    ];

    struct Screen {
        setup: Setup,
        fonts: Fonts,
        size: (i32, i32),
        has_model: bool,
    }

    impl Screen {
        fn new() -> Self {
            let mut setup = Setup::default();
            setup.open(Section::Keyboard);
            let mut screen = Screen {
                setup,
                fonts: Fonts::new(),
                size: (1024, 768),
                has_model: true,
            };
            screen.draw();
            screen
        }

        /// Everything is there: a network, models, disks and the time.
        fn full() -> Self {
            let mut screen = Screen::new();
            let setup = &mut screen.setup;
            setup.network = Some(online());
            setup.computer.memory_mib = 8000;
            setup.models_connected();
            for event in events(three()) {
                setup.library(event);
            }
            setup.hardware(REPORT, true);
            setup.clock.event(time(CHRISTMAS_EVE, TimeSource::Network));
            for (number, content) in [(1, DiskContent::Windows), (2, DiskContent::Empty)] {
                let disk = disk(number, 500_000_000_000, content);
                setup.settings(SettingsEvent::Disk(disk));
            }
            screen
        }

        fn draw(&mut self) {
            let known = Known {
                cells: &[],
                model: match self.has_model {
                    true => OwnModel::Runs("Usual"),
                    false => OwnModel::Missing,
                },
                has_keyboard: true,
            };
            self.setup.view(&mut self.fonts, self.size, &known);
        }

        fn open(&mut self, section: Section) {
            self.setup.open(section);
            self.draw();
        }

        fn is_shown(&mut self, action: Action) -> bool {
            self.draw();
            self.setup.stops.iter().any(|stop| stop.action == action)
        }

        fn key(&mut self, key: Key) -> Option<Action> {
            let action = self.setup.key(&mut self.fonts, key);
            self.carry_out(action);
            action
        }

        fn press(&mut self, usage: u8) -> Option<Action> {
            self.key(Key {
                usage,
                ..Key::default()
            })
        }

        /// As the program around does it, without asking first.
        fn carry_out(&mut self, action: Option<Action>) {
            match action {
                Some(Action::Run(call)) => self.setup.run(call),
                Some(action) => self.setup.act(action),
                None => {}
            }
            self.draw();
        }

        /// Scrolls there with the focus, then uses the mouse.
        fn click(&mut self, action: Action) -> Option<Action> {
            self.draw();
            let stop = self.setup.stops.iter().find(|stop| stop.action == action);
            let stop = *stop.unwrap_or_else(|| panic!("{action:?} is not shown"));
            self.setup.show(&stop);
            self.draw();
            let hits = &self.setup.hits;
            let (area, _) = hits.iter().find(|hit| hit.1 == action).unwrap();
            let place = (area.x + area.width / 2, area.y + area.height / 2);
            let mut result = None;
            for button in [false, true, false] {
                result = self.setup.point(&mut self.fonts, place, button);
            }
            self.carry_out(result);
            result
        }

        fn write(&mut self, text: &str) {
            for letter in text.bytes() {
                self.press(match letter {
                    b' ' => keys::SPACE,
                    letter => keys::A + (letter - b'a'),
                });
            }
        }

        /// Without what is saved.
        fn caused(&mut self) -> Vec<Effect> {
            let mut effects = self.setup.take_effects();
            effects.retain(|effect| !matches!(effect, Effect::Settings(_)));
            effects
        }
    }

    #[test]
    fn enter_is_enough_at_the_first_start() {
        for size in [(1024, 768), (1920, 1080), (800, 600)] {
            let mut screen = Screen::full();
            screen.size = size;
            screen.open(Section::Keyboard);
            let main = screen.setup.hits.iter().find(|hit| hit.1 == Action::Finish);
            assert!(main.unwrap().0.bottom() <= size.1, "without scrolling");
            assert_eq!(screen.press(keys::ENTER), Some(Action::Finish));
            assert!(screen.setup.is_finished);
            screen.open(Section::Keyboard);
            screen.setup.take_effects();
            assert_eq!(screen.click(Action::Finish), Some(Action::Finish));
            assert_eq!(screen.setup.take_effects(), [], "it is saved already");
            assert_eq!(screen.press(keys::ESCAPE), Some(Action::Close));
        }
    }

    #[test]
    fn everything_works_without_a_mouse() {
        for size in [(1024, 768), (800, 600)] {
            let mut screen = Screen::full();
            screen.size = size;
            screen.setup.is_finished = true;
            screen.open(Section::Keyboard);
            for section in Section::ALL {
                assert_eq!(screen.setup.section, section);
                assert_eq!(screen.setup.focus, Some(Action::Open(section)));
                let mut seen = vec![];
                loop {
                    screen.press(keys::TAB);
                    let focus = screen.setup.focus.unwrap();
                    if seen.contains(&focus) {
                        break;
                    }
                    seen.push(focus);
                }
                assert_eq!(
                    seen.len(),
                    screen.setup.stops.len(),
                    "one action, one element"
                );
                for stop in &screen.setup.stops {
                    assert!(
                        seen.contains(&stop.action),
                        "{section:?}, {stop:?}, {seen:?}"
                    );
                }
                screen.setup.focus = Some(Action::Open(section));
                screen.press(keys::DOWN);
            }
            screen.press(keys::UP);
            assert_eq!(screen.setup.section, Section::Place);
        }
    }

    #[test]
    fn sharing_is_chosen_for_each_part_and_saved() {
        let mut screen = Screen::full();
        screen.open(Section::Sharing);
        screen.setup.take_effects();
        for part in Part::ALL {
            for consent in Consent::ALL {
                assert!(screen.is_shown(Action::Share(part, consent)));
            }
        }
        screen.click(Action::Share(Part::View, Consent::Never));
        assert_eq!(screen.setup.consents.of(Part::View), Consent::Never);
        assert_eq!(screen.setup.consents.of(Part::Driver), Consent::Ask);
        let saved = SettingsRequest::Set {
            name: "share.view".into(),
            value: "never".into(),
        };
        assert_eq!(screen.setup.take_effects(), [Effect::Settings(saved)]);

        let mut after = Setup::default();
        after.settings(SettingsEvent::Value {
            name: "share.view".into(),
            value: "never".into(),
        });
        assert_eq!(after.consents, screen.setup.consents);
    }

    #[test]
    fn the_focus_is_always_visible() {
        let mut screen = Screen::full();
        screen.size = (800, 600);
        screen.setup.settings(SettingsEvent::Saving(Saving::Fails));
        for section in Section::ALL {
            screen.open(section);
            for _ in 0..60 {
                screen.press(keys::TAB);
                let focus = screen.setup.focus.unwrap();
                let hits = &screen.setup.hits;
                assert!(hits.iter().any(|hit| hit.1 == focus), "{focus:?}");
            }
        }
    }

    #[test]
    fn the_keyboard_can_be_tried() {
        let mut screen = Screen::new();
        let german = Action::Run(Call::SetKeyboard(Layout::German));
        assert_eq!(screen.click(german), Some(german));
        assert_eq!(screen.setup.layout, Layout::German);
        screen.write("y");
        assert_eq!(screen.setup.trial.text(), "z", "writing begins at once");
        assert_eq!(screen.press(keys::ENTER), None);
        assert_eq!(screen.press(keys::ESCAPE), Some(Action::Close));
        let set = SettingsRequest::Set {
            name: "keyboard".into(),
            value: "german".into(),
        };
        assert_eq!(screen.setup.take_effects(), [Effect::Settings(set)]);
    }

    #[test]
    fn a_zone_is_found_by_writing() {
        let mut screen = Screen::full();
        screen.open(Section::Zone);
        screen.write("berl");
        let berlin = evolos_zones::find("Europe/Berlin").unwrap();
        assert!(screen.is_shown(zone_action(berlin)));
        assert_eq!(screen.press(keys::ENTER), Some(zone_action(berlin)));
        assert_eq!(screen.setup.clock.zone.name, "Europe/Berlin");
        assert!(screen.setup.zone_search.is_blank());
        let set = SettingsRequest::Set {
            name: "zone".into(),
            value: "Europe/Berlin".into(),
        };
        assert_eq!(screen.setup.take_effects(), [Effect::Settings(set)]);

        screen.write("qqq");
        assert_eq!(screen.press(keys::ENTER), None, "no zone has this name");
        screen.setup.zone_search.clear();
        screen.click(Action::AllZones);
        let last = zone_action(ZONES.last().unwrap());
        assert!(screen.is_shown(last));
        assert_eq!(screen.click(last), Some(last));
        assert_eq!(screen.setup.clock.zone.name, ZONES.last().unwrap().name);
        assert!(!screen.is_shown(last), "the list is closed again");
    }

    #[test]
    fn the_time_can_be_checked_once_a_minute() {
        let mut screen = Screen::new();
        screen.open(Section::Zone);
        assert!(!screen.is_shown(Action::CheckTime), "nobody could answer");
        let mut screen = Screen::full();
        screen.open(Section::Zone);
        screen.click(Action::CheckTime);
        assert_eq!(screen.caused(), [Effect::Time(TimeRequest::Check)]);
        assert!(!screen.is_shown(Action::CheckTime));
    }

    #[test]
    fn a_model_is_loaded_after_a_question() {
        let mut screen = Screen::full();
        screen.open(Section::Model);
        screen.click(Action::Show(2));
        screen.click(Action::Load(2));
        assert_eq!(screen.setup.focus, Some(Action::Cancel));
        screen.press(keys::ENTER);
        assert_eq!(
            screen.setup.question, None,
            "holding Enter must not confirm"
        );
        screen.click(Action::Load(2));
        screen.press(keys::ESCAPE);
        assert_eq!(screen.caused(), []);
        screen.click(Action::Load(2));
        assert!(!screen.is_shown(Action::Close), "the card covers all");
        screen.click(Action::Agree);
        let id = || "large".into();
        let get = LibraryRequest::Get { id: id() };
        assert_eq!(screen.caused(), [Effect::Library(get)]);

        let state = |state| LibraryEvent::State { id: id(), state };
        let done = 2_000_000_000;
        for new in [ModelState::Loading { done }, ModelState::Waiting { done }] {
            screen.setup.library(state(new));
            screen.setup.shown = Some(id());
            assert!(!screen.is_shown(Action::Load(2)));
            screen.click(Action::Show(0));
            assert!(!screen.is_shown(Action::Load(0)), "one after the other");
            screen.click(Action::StopLoading);
            assert_eq!(screen.caused(), [Effect::Library(LibraryRequest::Stop)]);
        }

        screen.setup.library(state(ModelState::OnStick));
        screen.click(Action::Show(2));
        screen.click(Action::Next(2));
        screen.setup.library(state(ModelState::Next));
        assert!(screen.is_shown(Action::Run(Call::Restart)));
        screen.click(Action::Show(1));
        screen.click(Action::Next(1));
        screen.setup.library(state(ModelState::OnStick));
        screen.click(Action::Show(2));
        screen.click(Action::Remove(2));
        let expected = [
            LibraryRequest::Use { id: id() },
            LibraryRequest::Use { id: "usual".into() },
            LibraryRequest::Remove { id: id() },
        ];
        assert_eq!(screen.caused(), expected.map(Effect::Library));
    }

    #[test]
    fn a_search_leads_to_the_first_model_in_the_network() {
        let found = |screen: &mut Screen| {
            let model = model(SERVER, "gemma3:4b");
            screen.setup.models(ModelsEvent::Found(model));
            screen.draw();
        };
        let search = || {
            let mut screen = Screen::full();
            screen.size = (1024, 600);
            screen.setup.is_finished = true;
            screen.setup.run(Call::FindModels(None));
            screen.setup.open_search();
            screen.draw();
            screen
        };
        let is_visible = |screen: &Screen, action| {
            let area = screen.setup.scroll.area;
            let hit = screen.setup.hits.iter().find(|hit| hit.1 == action);
            hit.is_some_and(|(place, _)| area.contains((place.x + 1, place.bottom() - 1)))
        };
        let mut screen = search();
        let area = screen.setup.scroll.area;
        let heading = screen.setup.others_at - area.y;
        assert!((0..area.height / 2).contains(&heading), "{heading}");
        found(&mut screen);
        assert_eq!(screen.setup.focus, Some(Action::UseModel(0)));
        assert!(is_visible(&screen, Action::UseModel(0)));

        let mut screen = search();
        screen.press(keys::TAB);
        let focus = screen.setup.focus;
        found(&mut screen);
        assert_eq!(screen.setup.focus, focus, "nothing takes it away");
    }

    #[test]
    fn only_what_a_person_loaded_can_be_removed() {
        let mut screen = Screen::full();
        screen.open(Section::Model);
        let change = |screen: &mut Screen, id: &str, state| {
            let id = id.into();
            screen.setup.library(LibraryEvent::State { id, state });
        };
        change(&mut screen, "usual", ModelState::OnStick);
        screen.click(Action::Show(1));
        assert!(screen.is_shown(Action::Next(1)));
        assert!(!screen.is_shown(Action::Remove(1)), "it came with EvolOS");

        screen.click(Action::Show(2));
        for problem in [LibraryProblem::Memory, LibraryProblem::Damaged] {
            change(&mut screen, "large", ModelState::Failed(problem));
            assert!(!screen.is_shown(Action::Load(2)), "it is there already");
            screen.setup.act(Action::Load(2));
            assert_eq!(screen.setup.question, None);
            screen.click(Action::Remove(2));
        }
        let remove = || Effect::Library(LibraryRequest::Remove { id: "large".into() });
        assert_eq!(screen.caused(), [remove(), remove()]);
    }

    #[test]
    fn an_outdated_model_can_be_used_and_loaded_again() {
        let mut screen = Screen::full();
        screen.open(Section::Model);
        let id = "large".to_string();
        let bytes = 2_400_000_000;
        let state = ModelState::Outdated { bytes };
        screen.setup.library(LibraryEvent::State { id, state });
        screen.setup.library(LibraryEvent::Room(100_000_000));
        screen.click(Action::Show(2));
        screen.click(Action::Next(2));
        screen.click(Action::Remove(2));
        screen.click(Action::Load(2));
        screen.click(Action::Agree);
        let id = || "large".into();
        let expected = [
            LibraryRequest::Use { id: id() },
            LibraryRequest::Remove { id: id() },
            LibraryRequest::Get { id: id() },
        ];
        assert_eq!(screen.caused(), expected.map(Effect::Library));
        screen.setup.library(LibraryEvent::Room(99_999_999));
        assert!(
            !screen.is_shown(Action::Load(2)),
            "the old one is too small"
        );
        screen.setup.network = None;
        assert!(screen.is_shown(Action::Next(2)), "also without a network");
    }

    #[test]
    fn the_included_model_replaces_one_that_does_not_run() {
        let mut screen = Screen::full();
        screen.open(Section::Model);
        for (id, state) in [
            ("usual", ModelState::OnStick),
            ("large", ModelState::Running),
        ] {
            let id = id.into();
            screen.setup.library(LibraryEvent::State { id, state });
        }
        assert!(!screen.is_shown(Action::Next(1)), "the large one answers");
        screen.has_model = false;
        screen.click(Action::Next(1));
        let id = "usual".into();
        let expected = Effect::Library(LibraryRequest::Use { id });
        assert_eq!(screen.caused(), [expected]);
    }

    #[test]
    fn a_refused_model_gives_way_once() {
        let state = |id: &str, state| LibraryEvent::State {
            id: id.into(),
            state,
        };
        let mut setup = Setup::default();
        setup.own_model_refused();
        for event in events(three()) {
            setup.library(event);
        }
        setup.own_model_refused();
        assert_eq!(setup.take_effects(), [], "the included one runs");

        setup.library(state("usual", ModelState::OnStick));
        setup.library(state("large", ModelState::Running));
        setup.library(state("small", ModelState::Next));
        setup.own_model_refused();
        assert_eq!(setup.take_effects(), [], "somebody chose another one");
        assert_eq!(setup.successor(), Some(("LARGE", "SMALL")));

        setup.library(state("small", ModelState::OnStick));
        assert_eq!(setup.successor(), None);
        setup.own_model_refused();
        let id = "usual".into();
        let expected = Effect::Library(LibraryRequest::Use { id });
        assert_eq!(setup.take_effects(), [expected]);
        setup.own_model_refused();
        setup.library(state("usual", ModelState::Next));
        assert_eq!(setup.successor(), Some(("LARGE", "USUAL")));
        setup.library(state("usual", ModelState::OnStick));
        setup.own_model_refused();
        assert_eq!(setup.take_effects(), [], "a person wants the large one");
    }

    #[test]
    fn the_recommended_model_is_one_click_away() {
        let mut screen = Screen::full();
        screen.open(Section::Model);
        screen.click(Action::Recommended);
        assert_eq!(screen.setup.question, Some(Question::Load("large".into())));
        screen.click(Action::Cancel);
        let change = |screen: &mut Screen, state| {
            let id = "large".into();
            screen.setup.library(LibraryEvent::State { id, state });
        };
        for state in [ModelState::Checking, ModelState::Next, ModelState::Running] {
            change(&mut screen, state);
            assert!(!screen.is_shown(Action::Recommended));
            screen.setup.act(Action::Recommended);
        }
        assert_eq!(screen.caused(), []);
        change(&mut screen, ModelState::OnStick);
        screen.click(Action::Recommended);
        let id = "large".into();
        let next = Effect::Library(LibraryRequest::Use { id });
        assert_eq!(screen.caused(), [next]);
        screen.setup.computer.memory_mib = 4000;
        assert!(!screen.is_shown(Action::Recommended), "it does not fit");
    }

    #[test]
    fn what_does_not_fit_cannot_be_loaded() {
        let load = Action::Load(2);
        let hinder: [fn(&mut Setup); 4] = [
            |setup| setup.computer.memory_mib = 6143,
            |setup| setup.network = None,
            |setup| setup.library(LibraryEvent::Room(2_499_999_999)),
            |setup| setup.library_lost(),
        ];
        for (number, hinder) in hinder.iter().enumerate() {
            let mut screen = Screen::full();
            screen.open(Section::Model);
            screen.click(Action::Show(2));
            assert!(screen.is_shown(load));
            screen.click(load);
            hinder(&mut screen.setup);
            screen.setup.act(load);
            screen.setup.act(Action::Cancel);
            assert!(!screen.is_shown(load), "{number}");
            assert_eq!(screen.caused(), []);
        }
        let mut screen = Screen::full();
        screen.open(Section::Model);
        screen.click(Action::Show(2));
        screen.click(load);
        screen.setup.library(LibraryEvent::Room(5));
        assert_eq!(screen.setup.question, None, "the question is out of date");
        assert!(screen.is_shown(Action::Close));
    }

    #[test]
    fn a_new_list_does_not_change_what_a_click_means() {
        let mut screen = Screen::full();
        screen.open(Section::Model);
        screen.click(Action::Show(2));
        screen.setup.focus = Some(Action::Load(2));
        let mut offers = three();
        offers.reverse();
        events(offers.clone())
            .into_iter()
            .for_each(|event| screen.setup.library(event));
        assert_eq!(screen.press(keys::ENTER), None);
        assert_eq!(screen.setup.shown.as_deref(), Some("large"));
        screen.click(Action::Load(0));
        assert_eq!(screen.setup.question, Some(Question::Load("large".into())));
    }

    fn allow() -> Effect {
        Effect::Network(NetworkRequest::Allow(SERVER.parse().unwrap()))
    }

    fn using(names: &[&str]) -> Effect {
        let models = names.iter().map(|name| model(SERVER, name)).collect();
        Effect::Models(ModelsRequest::Use(models))
    }

    const FIND: Action = Action::Run(Call::FindModels(None));

    fn with_models() -> Screen {
        let mut screen = Screen::full();
        screen.open(Section::Model);
        screen.click(FIND);
        assert_eq!(screen.caused(), [Effect::Network(NetworkRequest::Search)]);
        assert!(!screen.is_shown(FIND), "it is already searching");
        for name in ["gemma3:4b", "qwen3:30b"] {
            let found = ModelsEvent::Found(model(SERVER, name));
            screen.setup.models(found);
        }
        screen.setup.models(ModelsEvent::Searched);
        assert!(screen.is_shown(FIND));
        screen
    }

    #[test]
    fn another_model_answers_only_after_a_question() {
        let mut screen = with_models();
        screen.click(Action::UseModel(0));
        assert_eq!(screen.setup.question, Some(Question::UseModel(0)));
        screen.press(keys::ENTER);
        assert_eq!(screen.setup.question, None);
        assert_eq!(screen.caused(), []);
        screen.click(Action::UseModel(0));
        screen.click(Action::Agree);
        assert_eq!(screen.caused(), [allow(), using(&["gemma3:4b"])]);
        screen.click(Action::UseModel(1));
        assert_eq!(screen.setup.question, None, "once for each server");
        let both = using(&["qwen3:30b", "gemma3:4b"]);
        assert_eq!(screen.caused(), [allow(), both.clone()]);

        screen.setup.network_connected();
        screen.setup.models_connected();
        assert_eq!(screen.caused(), [allow(), both], "new cells are told");
        screen.click(Action::RemoveModel(0));
        assert_eq!(screen.caused(), [using(&["qwen3:30b"])]);
        screen.click(Action::UseThisPc);
        assert_eq!(screen.caused(), [using(&[])]);
    }

    const PASSPHRASE: Action = Action::Write(Field::Passphrase);

    fn opened(screen: &mut Screen, models: &[RemoteModel], state: KeysState) {
        screen.setup.keys(KeysEvent::Models(models.to_vec()));
        screen.setup.keys(KeysEvent::State(state));
        screen.draw();
    }

    #[test]
    fn a_passphrase_leads_to_a_model_in_the_cloud() {
        let mut screen = Screen::full();
        opened(&mut screen, &[], KeysState::NoFile);
        screen.open(Section::Model);
        assert!(!screen.is_shown(PASSPHRASE));
        opened(&mut screen, &[], KeysState::Locked);
        screen.setup.open_keys();
        screen.draw();
        assert_eq!(screen.setup.focus, Some(PASSPHRASE));
        assert!(!screen.is_shown(Action::Unlock), "nothing is written");
        screen.press(keys::ENTER);
        assert_eq!(screen.caused(), []);

        screen.write("wrong");
        assert_eq!(screen.press(keys::ENTER), Some(Action::Unlock));
        let tries = |text: &str| Effect::Keys(KeysRequest::Open(text.into()));
        assert_eq!(screen.caused(), [tries("wrong")]);
        assert!(screen.setup.passphrase.letters().is_empty());
        assert!(!screen.is_shown(PASSPHRASE), "one attempt at a time");
        screen.setup.act(Action::Unlock);
        assert_eq!(screen.caused(), []);
        screen.setup.keys(KeysEvent::WrongPassphrase);
        opened(&mut screen, &[], KeysState::Locked);
        assert!(screen.setup.keys.is_wrong);
        assert_eq!(screen.setup.focus, Some(PASSPHRASE), "to write it again");
        screen.write("right");
        assert!(!screen.setup.keys.is_wrong);
        screen.click(Action::Unlock);
        assert_eq!(screen.caused(), [tries("right")]);

        let flash = cloud(Cloud::Mistral, "flash");
        opened(&mut screen, core::slice::from_ref(&flash), KeysState::Open);
        assert_eq!(screen.setup.focus, Some(Action::UseModel(0)));
        screen.press(keys::ENTER);
        assert_eq!(screen.setup.question, Some(Question::UseModel(0)));
        assert_eq!(screen.caused(), [], "a person has to agree");
        screen.click(Action::Agree);
        let using = Effect::Models(ModelsRequest::Use(vec![flash]));
        assert_eq!(screen.caused(), [using]);
        assert_eq!(screen.setup.locked_model(), None);
        screen.setup.keys_lost();
        assert_eq!(screen.setup.locked_model(), None, "nobody asks for it yet");
        opened(&mut screen, &[], KeysState::Locked);
        assert_eq!(screen.setup.locked_model().unwrap().name, "flash");
    }

    #[test]
    fn the_passphrase_stays_nowhere() {
        let mut screen = Screen::full();
        opened(&mut screen, &[], KeysState::Locked);
        screen.setup.open_keys();
        screen.draw();
        screen.write("secret");
        screen.open(Section::Network);
        screen.open(Section::Model);
        assert!(screen.setup.passphrase.letters().is_empty());
        screen.setup.open_keys();
        screen.draw();
        screen.write("secret");
        screen.press(keys::ENTER);
        let effects = screen.setup.take_effects();
        assert!(!format!("{effects:?}").contains("secret"));
        assert_eq!(screen.setup.settings.connected(), []);
    }

    #[test]
    fn closed_keys_take_back_an_open_question() {
        let mut screen = Screen::full();
        screen.open(Section::Model);
        let flash = [cloud(Cloud::Mistral, "flash")];
        opened(&mut screen, &flash, KeysState::Open);
        screen.click(Action::UseModel(0));
        opened(&mut screen, &[], KeysState::Locked);
        assert_eq!(screen.setup.question, None);
        screen.setup.act(Action::Agree);
        assert_eq!(screen.caused(), []);
    }

    #[test]
    fn a_new_search_takes_back_an_open_question() {
        let mut screen = with_models();
        screen.click(Action::UseModel(1));
        assert_eq!(screen.setup.question, Some(Question::UseModel(1)));
        screen.setup.run(Call::FindModels(None));
        assert_eq!(screen.setup.question, None);
    }

    #[test]
    fn a_computer_is_asked_by_hand() {
        let ask = |screen: &mut Screen, address: &str| {
            screen.setup.remote.clear();
            let letters = address.chars();
            letters.for_each(|letter| screen.setup.remote.insert(letter));
            screen.click(Action::FindOnComputer);
            screen.caused()
        };
        let mut screen = Screen::full();
        screen.open(Section::Model);
        for wrong in ["203.0.113.7", "nonsense", "192.168.1.300"] {
            assert_eq!(ask(&mut screen, wrong), [], "{wrong}");
            assert!(screen.setup.is_computer_wrong);
        }
        let request = Effect::Models(ModelsRequest::Ask(SERVER.parse().unwrap()));
        assert_eq!(ask(&mut screen, SERVER), [allow(), request]);
        assert!(!screen.setup.is_computer_wrong);
    }

    #[test]
    fn a_check_reaches_for_github() {
        let mut screen = Screen::full();
        assert_eq!(screen.setup.probe, None);
        screen.setup.fetcher_connected();
        assert_eq!(screen.caused(), [], "never without being asked");
        let get = |id| {
            let address = network::PROBE.into();
            Effect::Fetch(FetchRequest::Get { id, address })
        };
        screen.open(Section::Network);
        screen.click(Action::CheckNetwork);
        let check = Effect::Network(NetworkRequest::Check);
        assert_eq!(screen.caused(), [check.clone(), get(1)]);
        assert_eq!(screen.setup.probe, Some(Probe::Running));
        screen.setup.fetched(FetchEvent::Found { id: 1, size: 9 });
        assert_eq!(screen.setup.probe, Some(Probe::Reached));
        assert_eq!(screen.caused(), [Effect::Fetch(FetchRequest::Stop)]);
        let problem = FetchProblem::Broken;
        screen.setup.fetched(FetchEvent::Failed { id: 1, problem });
        assert_eq!(screen.setup.probe, Some(Probe::Reached), "it broke later");

        screen.click(Action::CheckNetwork);
        assert_eq!(screen.caused(), [check, get(2)]);
        let problem = FetchProblem::Date;
        screen.setup.fetched(FetchEvent::Failed { id: 1, problem });
        assert_eq!(screen.setup.probe, Some(Probe::Running), "an old answer");
        screen.setup.fetched(FetchEvent::Failed { id: 2, problem });
        assert_eq!(screen.setup.probe, Some(Probe::Failed(problem)));
        screen.setup.fetcher_lost();
        assert_eq!(screen.setup.probe, None);
    }

    #[test]
    fn only_a_working_network_can_be_checked() {
        let mut screen = Screen::new();
        screen.open(Section::Network);
        assert!(!screen.is_shown(Action::CheckNetwork), "nothing is known");
        let automatic = Action::Run(Call::SetAddress(Addressing::Automatic));
        screen.setup.network = Some(online());
        assert!(screen.is_shown(Action::CheckNetwork) && !screen.is_shown(automatic));
        screen.setup.network = Some(NetworkState {
            automatic: false,
            ..online()
        });
        screen.click(automatic);
        let set = Effect::Network(NetworkRequest::Set(Addressing::Automatic));
        assert_eq!(screen.caused(), [set]);
    }

    #[test]
    fn the_hardware_report_arrives_in_parts() {
        let mut setup = Setup::default();
        let (start, end) = REPORT.split_at(30);
        setup.hardware(start, false);
        assert_eq!((&setup.hardware, setup.missing_drivers()), (&None, None));
        setup.hardware(end, true);
        assert_eq!(setup.hardware.as_deref(), Some(REPORT));
        assert_eq!(setup.missing_drivers(), Some(2));
        setup.settings(SettingsEvent::ReportSaved(true));
        assert!(setup.is_hardware_saved);
        setup.settings_connected();
        assert!(!setup.is_hardware_saved, "the service says it again");
    }

    #[test]
    fn settings_survive_a_restart() {
        let fixed = network::wish(network::EXAMPLE);
        let Some(network::Wish::Use(address)) = fixed else {
            panic!("{fixed:?}");
        };
        let mut screen = with_models();
        screen.click(Action::UseModel(0));
        screen.click(Action::Agree);
        screen.click(Action::UseModel(1));
        let setup = &mut screen.setup;
        setup.run(Call::SetKeyboard(Layout::German));
        setup.run(Call::SetAddress(address));
        setup.set_zone(&ZONES[7]);
        setup.act(Action::Finish);
        setup.take_effects();
        setup.settings_connected();
        let saved = setup.take_effects();

        let mut setup = Setup::default();
        for effect in saved {
            let Effect::Settings(SettingsRequest::Set { name, value }) = effect else {
                continue;
            };
            setup.settings(SettingsEvent::Value { name, value });
        }
        assert_eq!(setup.layout, Layout::German);
        assert_eq!(setup.clock.zone.name, ZONES[7].name);
        assert!(setup.is_finished);
        setup.take_effects();
        setup.network_connected();
        setup.models_connected();
        let set = Effect::Network(NetworkRequest::Set(address));
        let both = using(&["qwen3:30b", "gemma3:4b"]);
        assert_eq!(setup.take_effects(), [set, allow(), both]);

        setup.act(Action::UseThisPc);
        setup.settings(SettingsEvent::Value {
            name: "model.1".into(),
            value: format!("{SERVER} gemma3:4b"),
        });
        assert!(!setup.models.has_chosen(), "the last word counts");
    }

    #[test]
    fn disks_come_and_go() {
        let mut screen = Screen::full();
        assert_eq!(screen.setup.disks.len(), 2);
        for number in [1, 1, 99] {
            screen.setup.settings(SettingsEvent::DiskGone { number });
        }
        assert_eq!(screen.setup.disks.len(), 1);
        screen.open(Section::Place);
        let first = screen.setup.inside.clone();
        assert!(first.is_empty(), "a disk offers nothing to click yet");
        screen.setup.settings_connected();
        assert!(
            screen.setup.disks.is_empty(),
            "the service names them again"
        );
    }

    fn strange() -> [alloc::string::String; 4] {
        [
            "".into(),
            "unbreakable".repeat(300),
            "\u{0}\n\t\u{202E}\u{1F600} \u{FFFD}".repeat(20),
            "many words ".repeat(400),
        ]
    }

    #[test]
    fn any_message_and_any_screen_is_fine() {
        let mut screen = Screen::full();
        for (number, text) in (0..5000).zip(strange().iter().cycle()) {
            let done = u64::MAX - number;
            let state = match number % 8 {
                0 => ModelState::Loading { done },
                1 => ModelState::Failed(LibraryProblem::NoRoom),
                2 => ModelState::Next,
                3 => ModelState::Running,
                4 => ModelState::Offered,
                5 => ModelState::Waiting { done },
                6 => ModelState::Outdated { bytes: done },
                _ => ModelState::Checking,
            };
            let mut offer = offer(&format!("{number}{text}"), number % 3, u32::MAX, state);
            (offer.about, offer.license) = (text.clone(), text.clone());
            (offer.name, offer.source) = (text.clone(), text.clone());
            let id = offer.id.clone();
            if number % 1000 == 0 {
                let is_new = number % 2000 == 0;
                screen
                    .setup
                    .library(LibraryEvent::List { count: 24, is_new });
            }
            screen.setup.library(LibraryEvent::Offer(offer));
            screen.setup.library(LibraryEvent::State { id, state });
            let mut disk = disk(number as u32, done, DiskContent::Empty);
            (disk.name, disk.about) = (text.clone(), text.clone());
            screen.setup.settings(SettingsEvent::Disk(disk));
            let name = text.chars().take(200).collect::<alloc::string::String>();
            let found = ModelsEvent::Found(model("10.0.0.1:1", &name));
            screen.setup.models(found);
            let name = text.clone();
            let value = text.clone();
            screen.setup.settings(SettingsEvent::Value { name, value });
        }
        for source in [TimeSource::Network, TimeSource::Computer] {
            for started in [0, u64::MAX] {
                screen.setup.clock.event(time(started, source));
                walk(&mut screen);
            }
        }
        let faults = [
            KeyFileFault::Damaged,
            KeyFileFault::Unsupported,
            KeyFileFault::TooLarge,
            KeyFileFault::TooCostly,
        ];
        let states = [
            KeysState::Unknown,
            KeysState::NoFile,
            KeysState::Locked,
            KeysState::Open,
        ];
        for state in states.into_iter().chain(faults.map(KeysState::Unusable)) {
            for cloud in [Cloud::Mistral, Cloud::Foundry] {
                let status = u16::MAX;
                screen.setup.keys(KeysEvent::Answered { cloud, status });
            }
            opened(&mut screen, &[], state);
            walk(&mut screen);
            let models = strange().map(|name| cloud(Cloud::Foundry, &name));
            opened(&mut screen, &models, state);
            walk(&mut screen);
        }
        for text in strange() {
            screen.setup.hardware(&(REPORT.repeat(9) + &text), true);
            walk(&mut screen);
        }
    }

    fn walk(screen: &mut Screen) {
        for size in SIZES {
            screen.size = size;
            for section in Section::ALL {
                screen.open(section);
                for usage in [keys::RIGHT, keys::TAB, keys::PAGE_DOWN, keys::TAB, keys::UP] {
                    screen.press(usage);
                }
                screen.setup.wheel(i32::MIN);
                screen.setup.wheel(i32::MAX);
            }
        }
    }

    #[test]
    fn no_action_needs_what_it_names() {
        let mut screen = Screen::full();
        for place in [0, 3, 200, usize::MAX] {
            for action in [
                Action::Zone(place),
                Action::Show(place),
                Action::Load(place),
                Action::Next(place),
                Action::Remove(place),
                Action::UseModel(place),
                Action::Agree,
                Action::RemoveModel(place),
                Action::StopLoading,
                Action::FindOnComputer,
                Action::Unlock,
                Action::Agree,
                Action::Recommended,
                Action::Cancel,
            ] {
                screen.setup.act(action);
                screen.draw();
            }
        }
        let caused = screen.caused();
        let gets = |effect: &&Effect| matches!(effect, Effect::Library(LibraryRequest::Get { .. }));
        assert_eq!(
            caused.iter().filter(gets).count(),
            1,
            "only the one agreed to"
        );
    }
}
