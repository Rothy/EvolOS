//! What the user wants to happen.

use super::{Question, Setup};
use crate::{
    Action, Effect,
    library::is_unusable,
    network::{self, Probe},
};
use evolos_actions::Call;
use evolos_elements::flow::Scroll;
use evolos_protocol::{
    Addressing, FetchRequest, KeysRequest, KeysState, LibraryRequest, MixerRequest, ModelList,
    ModelOffer, ModelState, NetworkRequest, TimeRequest, UpdateRequest, WifiKey, WifiRequest,
};
use evolos_zones::{ZONES, Zone};

impl Setup {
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
                let card = network::card_for(addressing, &self.network);
                self.use_addressing(addressing, card);
                self.effects.extend(self.settings.address(addressing, card));
            }
            Call::FindModels(computer) if self.models.is_connected => {
                self.forget_model();
                self.effects.extend(self.models.find(computer));
            }
            Call::Set(id, change) => self.set(id, change),
            Call::Undo => self.undo(),
            Call::Do(id) => self.do_job(id),
            Call::SetTimeZone(None)
            | Call::FindModels(_)
            | Call::OpenSettings
            | Call::ShowHardware
            | Call::MakeTool
            | Call::OpenView
            | Call::OpenPage(_)
            | Call::Choose(_)
            | Call::ShowDevices
            | Call::ReadDevice(_)
            | Call::SwitchDevice(..)
            | Call::ShowCamera
            | Call::Restart
            | Call::UseView
            | Call::ChangeView
            | Call::MakeAutomation
            | Call::ChangeAutomation
            | Call::RemoveAutomation
            | Call::ChangeRooms
            | Call::ShutDown => {}
        }
    }

    fn save_models(&mut self) {
        let models = self.models.list();
        self.effects.extend(self.settings.models(models));
    }

    pub(super) fn ask_network(&mut self, request: NetworkRequest) {
        self.effects.push(Effect::Network(request));
    }

    pub(super) fn use_addressing(&mut self, addressing: Addressing, card: Option<[u8; 6]>) {
        self.addressing = Some((addressing, card));
        self.ask_network(NetworkRequest::Set { addressing, card });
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
        let mut lines = self.network.iter();
        lines.any(|line| line.hardware_address.is_some())
    }

    /// Without an address there is nobody to find.
    pub(crate) fn can_find(&self) -> bool {
        self.has_address() && self.models.is_connected && !self.models.is_busy()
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

    pub(crate) fn ask(&mut self, question: Question) {
        self.question = Some(question);
        self.dialog = Scroll::default();
        self.asked_at = self.focus.replace(Action::Cancel);
    }

    /// What `Finish`, `Close`, `Run` and most actions for a device mean beyond
    /// this view is up to the program around it.
    pub fn act(&mut self, action: Action) {
        let offer = |place: usize| self.library.offers().get(place);
        let id = |place| offer(place).map(|offer| offer.id.clone());
        match action {
            Action::Open(section) => {
                if self.section != section {
                    self.section = section;
                    self.jumps = true;
                    self.passphrase.clear();
                    self.wifi.close();
                    self.enter_wifi();
                }
            }
            Action::Finish if self.is_finished => {}
            Action::Finish => {
                self.is_finished = true;
                self.effects.extend(self.settings.finished());
            }
            Action::Close
            | Action::Run(_)
            | Action::OpenCamera(_)
            | Action::Build(_)
            | Action::StartAgain(_)
            | Action::LookForDriver(_) => {}
            Action::LoadDriver(index) => self.ask_to_load(index),
            Action::ShareDriver(ids) => self.share_driver(ids),
            Action::RemoveDriver(ids) => self.ask(Question::RemoveDriver(ids)),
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
            Action::Update(mode) => self.choose_update_mode(mode),
            Action::FindUpdate => self.ask_updates(UpdateRequest::Check),
            Action::InstallUpdate => self.ask_updates(UpdateRequest::Install),
            Action::TrySound => self.effects.push(Effect::Sound(MixerRequest::Try)),
            Action::StopUpdate => self.ask_updates(UpdateRequest::Stop),
            Action::Part(part) => self.ask_about_part(part),
            Action::Install(number) => {
                if let Some(disk) = self.installable(number) {
                    self.ask(Question::Install(disk.clone()));
                }
            }
            Action::CopyKeys => {
                if let Some(stick) = self.copyable() {
                    self.ask(Question::CopyKeys(stick));
                }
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
                self.try_passphrase(passphrase);
            }
            Action::LookAgain if self.can_look() => {
                self.focus = None;
                self.effects.push(Effect::Keys(KeysRequest::Look));
            }
            Action::Unlock | Action::LookAgain => {}
            Action::CheckNetwork => self.check_network(),
            Action::ChooseWifi(place) => self.choose_wifi(place),
            Action::JoinWifi => self.join_chosen_wifi(),
            Action::MakeKeys => self.make_keys(),
            Action::LookForWifi => self.look_for_wifi(),
            Action::LeaveWifi => self.effects.push(Effect::Wifi(WifiRequest::Leave)),
            Action::Agree => {
                self.focus = None;
                match self.question.take() {
                    Some(Question::Load(id)) => {
                        self.shown = Some(id.clone());
                        self.ask_library(LibraryRequest::Get { id });
                    }
                    Some(Question::UseModel(index)) => self.use_model(index),
                    Some(Question::Install(disk)) => self.install(disk),
                    Some(Question::CopyKeys(stick)) => self.copy_keys(stick),
                    Some(Question::OpenNetwork(name)) => self.join_wifi(name, WifiKey::Nothing),
                    Some(Question::RemoveDriver(ids)) => self.remove_driver(ids),
                    Some(Question::LoadDriver(ids)) => self.agree_to_load(ids),
                    Some(Question::Part(part, is_here)) => self.agree_to_part(part, is_here),
                    None => {}
                }
            }
            Action::Cancel => {
                self.question = None;
                self.focus = self.asked_at.take();
            }
        }
    }

    pub(crate) fn can_unlock(&self) -> bool {
        self.keys.can_try() && !self.passphrase.letters().is_empty()
    }

    pub fn try_passphrase(&mut self, passphrase: alloc::string::String) {
        self.keys.is_opening = true;
        self.keys.is_wrong = false;
        let open = KeysRequest::Open(passphrase);
        self.effects.push(Effect::Keys(open));
    }

    pub(crate) fn can_look(&self) -> bool {
        let has_looked = !matches!(self.keys.list, ModelList::None | ModelList::Looking);
        self.keys.state == KeysState::Open && has_looked
    }

    fn use_model(&mut self, index: usize) {
        self.effects.extend(self.models.choose(index));
        self.save_models();
    }

    pub(super) fn ask_library(&mut self, request: LibraryRequest) {
        self.effects.push(Effect::Library(request));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use crate::{
        Consent, Part, Section,
        models::tests::cloud,
        network::tests::{online, second},
    };
    use alloc::{format, vec};
    use evolos_protocol::{
        Address, Cloud, FetchEvent, FetchProblem, KeysEvent, LibraryEvent, LibraryProblem,
        ListProblem, ModelsRequest, NetworkState, RemoteModel, SettingsEvent, SettingsRequest,
        keys,
    };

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
        assert_eq!(screen.setup.consents.of(Part::Driver), Consent::Always);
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
        assert!(!screen.is_shown(Action::Next(2)), "it starts already");
        assert!(!screen.is_shown(Action::Run(Call::Restart)));
        screen.setup.library(LibraryEvent::State {
            id: "usual".into(),
            state: ModelState::OnStick,
        });
        screen.setup.library(state(ModelState::Running));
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
        screen.setup.network = Vec::new();
        assert!(screen.is_shown(Action::Next(2)), "also without a network");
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
            |setup| setup.network = Vec::new(),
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
    fn a_project_in_the_cloud_names_its_models() {
        let mut screen = Screen::full();
        opened(&mut screen, &[], KeysState::Locked);
        screen.setup.open_keys();
        screen.draw();
        screen.write("right");
        screen.press(keys::ENTER);
        screen.caused();
        let list = |screen: &mut Screen, models: &[RemoteModel], list| {
            screen.setup.keys(KeysEvent::Models(models.to_vec()));
            screen.setup.keys(KeysEvent::List(list));
            screen.setup.keys(KeysEvent::State(KeysState::Open));
            screen.draw();
        };
        list(&mut screen, &[], ModelList::Looking);
        assert!(!screen.is_shown(Action::LookAgain), "it is looking");
        list(&mut screen, &[], ModelList::Failed(ListProblem::Refused));
        assert_eq!(screen.setup.focus, Some(Action::LookAgain));
        screen.press(keys::ENTER);
        assert_eq!(screen.caused(), [Effect::Keys(KeysRequest::Look)]);
        list(&mut screen, &[], ModelList::Looking);
        let models = [cloud(Cloud::Claude, "opus"), cloud(Cloud::Foundry, "small")];
        list(&mut screen, &models, ModelList::Ready);
        assert_eq!(screen.setup.focus, Some(Action::UseModel(0)));
        assert!(screen.is_shown(Action::LookAgain));

        screen.press(keys::ENTER);
        screen.click(Action::Agree);
        screen.click(Action::UseModel(1));
        let asked = Some(Question::UseModel(1));
        assert_eq!(
            screen.setup.question, asked,
            "another company gets the chat"
        );
        screen.click(Action::Cancel);
        screen.setup.focus = Some(Action::UseThisPc);
        list(&mut screen, &models, ModelList::Looking);
        list(&mut screen, &models, ModelList::Ready);
        assert_eq!(screen.setup.focus, Some(Action::UseThisPc), "it is in use");
    }

    #[test]
    fn whoever_says_no_goes_on_where_they_were() {
        let mut screen = Screen::full();
        screen.open(Section::Model);
        screen.setup.focus = Some(Action::Recommended);
        for no in [keys::ENTER, keys::ESCAPE] {
            screen.press(keys::ENTER);
            assert!(screen.setup.question.is_some());
            screen.press(no);
            assert_eq!(screen.setup.question, None);
            screen.draw();
            assert_eq!(screen.setup.focus, Some(Action::Recommended));
        }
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
        screen.setup.network = vec![online()];
        assert!(screen.is_shown(Action::CheckNetwork) && !screen.is_shown(automatic));
        let own = NetworkState {
            automatic: false,
            ..online()
        };
        screen.setup.network = vec![online(), own];
        screen.click(automatic);
        let set = Effect::Network(NetworkRequest::Set {
            addressing: Addressing::Automatic,
            card: None,
        });
        assert_eq!(screen.caused(), [set]);
    }

    #[test]
    fn an_address_belongs_to_one_card() {
        let mut screen = Screen::new();
        screen.setup.network = vec![online(), second()];
        let near = Address {
            ip: [10, 0, 0, 9].into(),
            prefix: 8,
        };
        let addressing = Addressing::Fixed {
            address: near,
            router: None,
            names: None,
        };
        let card = second().hardware_address;
        screen.setup.run(Call::SetAddress(addressing));
        let set = Effect::Network(NetworkRequest::Set { addressing, card });
        assert_eq!(screen.setup.take_effects()[0], set);
        screen.setup.network_lost();
        screen.setup.network_connected();
        assert_eq!(screen.setup.take_effects()[0], set, "a new cell is told");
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
                Action::LookAgain,
                Action::Agree,
                Action::Recommended,
                Action::ChooseWifi(place),
                Action::JoinWifi,
                Action::LookForWifi,
                Action::LeaveWifi,
                Action::OpenCamera(place),
                Action::Build(place),
                Action::StartAgain(place),
                Action::LookForDriver(place),
                Action::LoadDriver(place),
                Action::MakeKeys,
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
