//! What Setup knows and does, without drawing it.

mod actions;
mod input;
#[cfg(test)]
pub(crate) mod tests;

use alloc::{string::String, vec::Vec};
use core::ops::Range;
use evolos_actions::Layout;
use evolos_elements::{
    editor::Editor,
    flow::{Scroll, Stop},
    paint::Rect,
};
use evolos_protocol::{
    Addressing, Computer, DeviceIds, DiskInfo, FetchEvent, FetchRequest, KeysEvent, KeysState,
    LibraryEvent, MAX_PASSPHRASE, ModelList, ModelOffer, ModelsEvent, NetworkRequest, NetworkStage,
    NetworkState, RemoteModel, Saving, SettingsEvent, SystemPart, TextJoin,
};
use evolos_zones::{ZONES, Zone, search};

use crate::{
    Action, Consents, Effect, Field, Section,
    clock::Clock,
    disks,
    drivers::Drivers,
    install::Installation,
    keys::Keys,
    library::Library,
    models::Models,
    network::Probe,
    other_keys::OtherKeys,
    parts::Parts,
    settings::{Setting, Settings},
    sound::Sound,
    updates::Updates,
    values::Before,
    wifi::Wifi,
};

/// Zones below the field before somebody asks for all.
pub(crate) const FEW_ZONES: usize = 5;

/// In letters. Each has at most four bytes.
pub const LONGEST_PASSPHRASE: usize = 200;
const _: () = assert!(LONGEST_PASSPHRASE * 4 <= MAX_PASSPHRASE);

/// Asked on a card above everything else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Question {
    /// Whether to load the model with this id.
    Load(String),
    /// Whether a chat may go to the computer or the provider of this model.
    UseModel(usize),
    /// Whether to erase this disk and install EvolOS there.
    Install(DiskInfo),
    /// Whether to copy the keys of the stick with this number.
    CopyKeys(u32),
    /// Whether to join this network, where everybody nearby can listen.
    OpenNetwork(String),
    /// Whether to remove the kept driver for these numbers.
    RemoveDriver(DeviceIds),
    /// Whether to load the driver of the list for these numbers.
    LoadDriver(DeviceIds),
    /// Whether to install this part of EvolOS, or to remove it.
    Part(SystemPart, bool),
}

pub struct Setup {
    pub layout: Layout,
    pub computer: Computer,
    /// The report about this PC, once it is there.
    pub(crate) hardware: Option<String>,
    hardware_parts: TextJoin,
    pub(crate) is_hardware_saved: bool,
    pub(crate) drivers: Drivers,
    /// One state for each line, the preferred one first.
    pub network: Vec<NetworkState>,
    /// What the user chose. A new network cell has to be told.
    addressing: Option<(Addressing, Option<[u8; 6]>)>,
    can_fetch: bool,
    pub(crate) probe: Option<Probe>,
    /// Number of the last probe.
    probes: u32,
    pub models: Models,
    pub keys: Keys,
    pub(crate) other_keys: OtherKeys,
    pub(crate) library: Library,
    pub(crate) disks: Vec<DiskInfo>,
    pub(crate) installation: Installation,
    pub clock: Clock,
    pub(crate) settings: Settings,
    pub consents: Consents,
    pub(crate) updates: Updates,
    pub(crate) sound: Sound,
    pub(crate) kiosk: crate::kiosk::Kiosk,
    pub(crate) parts: Parts,
    pub(crate) before: Option<Before>,
    /// The user was done with Setup, now or before an earlier start.
    pub is_finished: bool,
    /// What was chosen is not saved.
    pub cannot_save: bool,

    pub(crate) section: Section,
    pub(crate) question: Option<Question>,
    /// Where a person goes on who says no to the question.
    pub(crate) asked_at: Option<Action>,
    /// Id of the model in the list with its details.
    pub(crate) shown: Option<String>,
    pub(crate) shows_all_zones: bool,
    /// What was written is no computer in the network.
    pub(crate) is_computer_wrong: bool,
    pub(crate) trial: Editor,
    pub(crate) zone_search: Editor,
    pub(crate) remote: Editor,
    pub(crate) passphrase: Editor,
    pub(crate) wifi: Wifi,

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

    pub(crate) effects: Vec<Effect>,
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            layout: Layout::default(),
            computer: Computer::default(),
            hardware: None,
            hardware_parts: TextJoin::default(),
            is_hardware_saved: false,
            drivers: Drivers::default(),
            network: Vec::new(),
            addressing: None,
            can_fetch: false,
            probe: None,
            probes: 0,
            models: Models::default(),
            keys: Keys::default(),
            other_keys: OtherKeys::default(),
            library: Library::default(),
            disks: Vec::new(),
            installation: Installation::default(),
            clock: Clock::default(),
            settings: Settings::default(),
            consents: Consents::default(),
            updates: Updates::default(),
            sound: Sound::default(),
            kiosk: crate::kiosk::Kiosk::default(),
            parts: Parts::default(),
            before: None,
            is_finished: false,
            cannot_save: false,
            section: Section::Keyboard,
            question: None,
            asked_at: None,
            shown: None,
            shows_all_zones: false,
            is_computer_wrong: false,
            trial: Editor::line(80),
            zone_search: Editor::line(40),
            remote: Editor::line(40),
            passphrase: Editor::secret(LONGEST_PASSPHRASE),
            wifi: Wifi::default(),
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

impl Setup {
    pub fn take_effects(&mut self) -> Vec<Effect> {
        self.tell_parts();
        core::mem::take(&mut self.effects)
    }

    pub fn hardware(&mut self, text: &str, last: bool) {
        if let Some(report) = self.hardware_parts.add(text, last) {
            self.hardware = Some(report);
        }
    }

    /// The report about the devices in this PC, once all of it is here.
    pub fn report(&self) -> Option<&str> {
        self.hardware.as_deref()
    }

    pub fn network_connected(&mut self) {
        if let Some((addressing, card)) = self.addressing {
            self.ask_network(NetworkRequest::Set { addressing, card });
        }
        self.effects.extend(self.models.network_connected());
    }

    pub fn network_lost(&mut self) {
        self.network.clear();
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
        self.ask_for_keys(false);
    }

    pub fn keys(&mut self, event: KeysEvent) {
        let was_looking = self.keys.list == ModelList::Looking;
        let is_state = matches!(event, KeysEvent::State(_));
        let is_tried = self.keys.event(&event);
        let is_listed = was_looking && self.keys.list != ModelList::Looking;
        if let KeysEvent::Models(models) = event {
            self.opened(models);
        }
        let is_over = is_tried || is_listed && self.focus.is_none();
        if is_over && self.section == Section::Model && self.question.is_none() {
            let found = self.models.in_the_cloud();
            self.focus = match (self.keys.state, found.first()) {
                (KeysState::Locked, _) => Some(Action::Write(Field::Passphrase)),
                (_, Some(&(index, _))) => Some(Action::UseModel(index)),
                _ => self.can_look().then_some(Action::LookAgain),
            };
        }
        if is_state {
            self.ask_for_keys(is_tried);
        }
    }

    fn opened(&mut self, models: Vec<RemoteModel>) {
        if self.models.opened(models) {
            self.forget_numbers();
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
        self.check_keys_question();
        if !is_same(&before, self.library.offers()) {
            self.forget_numbers();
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

    pub fn loads_models(&self) -> bool {
        self.library.is_loading()
    }

    /// The program that keeps the models is gone, and with it the list.
    pub fn library_lost(&mut self) {
        self.library = Library::default();
        if matches!(self.question, Some(Question::Load(_))) {
            self.question = None;
        }
        self.forget_numbers();
    }

    pub fn settings_connected(&mut self) {
        self.is_hardware_saved = false;
        self.disks.clear();
        self.check_install_question();
        self.other_keys.connected();
        self.check_keys_question();
        self.effects.extend(self.settings.connected());
    }

    pub fn settings(&mut self, event: SettingsEvent) {
        let (name, value) = match event {
            SettingsEvent::Value { name, value } => (name, value),
            SettingsEvent::Saving(saving) => {
                self.cannot_save = saving == Saving::Fails;
                if saving == Saving::Done {
                    self.save_new_parts();
                }
                return;
            }
            SettingsEvent::ReportSaved(is_saved) => {
                self.is_hardware_saved = is_saved;
                return;
            }
            SettingsEvent::Disk(disk) => {
                disks::found(&mut self.disks, disk);
                return self.check_install_question();
            }
            SettingsEvent::DiskGone { number } => {
                self.disks.retain(|disk| disk.number != number);
                return self.check_install_question();
            }
            SettingsEvent::OtherKeys(stick) => {
                self.other_keys.found(stick);
                return self.check_keys_question();
            }
            SettingsEvent::KeysCopied(is_done) => {
                self.other_keys.copied(is_done);
                return self.check_keys_question();
            }
            SettingsEvent::AllSent => return self.parts.is_known(),
            SettingsEvent::KeepsWifi(_) => return,
        };
        if !self.settings.was_set(&name) {
            self.parts.was_used();
        }
        match self.settings.read(&name, &value) {
            Some(Setting::Keyboard(layout)) => self.layout = layout,
            Some(Setting::Address(addressing, card)) => self.use_addressing(addressing, card),
            Some(Setting::Model(model)) => self.effects.extend(self.models.restore(model)),
            Some(Setting::Zone(zone)) => self.clock.zone = zone,
            Some(Setting::Finished) => self.is_finished = true,
            Some(Setting::Share(part, consent)) => self.consents.set(part, consent),
            Some(Setting::Updates(mode)) => self.set_update_mode(mode, false),
            Some(Setting::Sound(loudness)) => self.restore_loudness(loudness),
            Some(Setting::Kiosk(view)) => self.restore_kiosk(view),
            Some(Setting::HiddenViews(views)) => self.restore_hidden_views(views),
            Some(Setting::Part(part, is_here)) => self.parts.restore(part, is_here),
            Some(Setting::DriverList(number)) => self.updates.driver_list = number,
            None => {}
        }
    }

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
        self.wifi.close();
        self.enter_wifi();
        self.other_keys.seen();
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

    /// The numbers of the models or devices mean others now, so nothing may be
    /// chosen by one. Everything else stays: the list can arrive while somebody writes
    /// or is about to press Enter.
    pub(crate) fn forget_numbers(&mut self) {
        let keeps = |action: &Action| {
            !matches!(
                action,
                Action::Show(_)
                    | Action::Load(_)
                    | Action::Next(_)
                    | Action::Remove(_)
                    | Action::UseModel(_)
                    | Action::RemoveModel(_)
                    | Action::OpenCamera(_)
                    | Action::Build(_)
                    | Action::StartAgain(_)
                    | Action::LookForDriver(_)
                    | Action::LoadDriver(_)
            )
        };
        self.focus = self.focus.filter(keeps);
        self.asked_at = self.asked_at.filter(keeps);
        self.hover = self.hover.filter(keeps);
        self.pressed = self.pressed.filter(keeps);
        self.hits.clear();
        self.stops.clear();
    }

    /// Nothing is chosen any more.
    fn leave(&mut self) {
        self.focus = None;
        self.hover = None;
        self.pressed = None;
        self.hits.clear();
        self.stops.clear();
    }

    pub(crate) fn has_address(&self) -> bool {
        let mut lines = self.network.iter();
        lines.any(|line| line.address.is_some())
    }

    pub fn is_online(&self) -> bool {
        let mut lines = self.network.iter();
        lines.any(|line| line.stage == NetworkStage::Online)
    }

    pub(crate) fn found_zones(&self) -> Vec<&'static Zone> {
        if self.zone_search.is_blank() && !self.shows_all_zones {
            return Vec::new();
        }
        search(&self.zone_search.text())
    }
}

pub(crate) fn zone_action(zone: &Zone) -> Action {
    let place = ZONES.iter().position(|one| one.name == zone.name);
    Action::Zone(place.unwrap_or(0))
}
