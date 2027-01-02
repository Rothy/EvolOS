//! What the user or the model wants to happen.

use super::{Action, App, Effect, Model, Question, STARTERS, View};
use crate::{
    hands::Deed,
    made::Origin,
    share::Page,
    upcycling, web,
    wish::{self, sentence},
};
use alloc::{
    format,
    string::{String, ToString},
};
use evolos_actions::{Call, Consent, Layout, is_wish_for_change, is_wish_for_view, wanted_camera};
use evolos_automation_view::{Action as ThingChange, net::Step};
use evolos_elements::flow::Scroll;
use evolos_protocol::{Choice, ModelRequest, ToManager};
use evolos_setup::{Section, clock, models, network};

impl App {
    pub fn act(&mut self, action: Action) {
        if let Some(part) = self.missing_part(action) {
            return self.offer_part(part, action);
        }
        match action {
            Action::Send => self.send(),
            Action::Stop => self.ask_model(ModelRequest::Stop),
            Action::NewChat if self.knows_messages() => {
                self.question = Some(Question::NewChat);
                self.focus = Some(Action::Cancel);
            }
            Action::NewChat | Action::ForgetChat => self.new_chat(),
            Action::Run(call) => self.run(call, true),
            Action::Power => {
                self.question = Some(Question::Power);
                self.focus = Some(Action::Cancel);
            }
            Action::Cancel if self.question == Some(Question::Device) => {
                if !self.is_card_new() {
                    self.leave_arrival();
                }
            }
            Action::Cancel => {
                match self.question.take() {
                    Some(Question::SignIn) => self.stop_sharing(),
                    Some(Question::Automation) => self.answer_automation(false),
                    Some(Question::Group) => self.cancel_group(),
                    Some(Question::Remote) => self.answer_manager(false),
                    Some(Question::Stopped) => self.close_stopped(),
                    Some(Question::Part(_)) => self.wanted_part = None,
                    _ => {}
                }
                self.web.asked = None;
                self.sharing.forget_offer();
                self.focus = None;
            }
            Action::Starter(index) => {
                self.focus = None;
                if self.can_ask() {
                    self.ask(STARTERS[index].to_string(), false);
                } else {
                    self.editor.clear();
                    STARTERS[index]
                        .chars()
                        .for_each(|letter| self.write(letter));
                }
            }
            Action::Latest => {
                self.scroll.follows = true;
                self.focus = self.field();
            }
            Action::ToggleCells if self.shown.is_none() => {
                // Only the chat and the made views have room for the menus.
                if self.is_in_system_view() {
                    self.show(View::Chat);
                }
                self.line.is_full = false;
                self.before_menu = None;
                let chat = self.cells.iter().position(|cell| cell.name == "chat");
                let cell = chat.unwrap_or(0);
                self.panel_scroll = Scroll::default();
                self.menu_scroll = Scroll::default();
                self.shown = Some(cell);
                self.focus = Some(Action::SelectCell(cell));
            }
            Action::ToggleCells | Action::ClosePanel => self.close_menu(),
            Action::ShowViews => {
                if self.shown.is_none() {
                    self.act(Action::ToggleCells);
                }
                let rooms = self.rooms_in_menu().into_iter();
                let views = self.kept.sorted(self.setup.clock.on_the_wall());
                let views = views.iter().map(|view| Action::OpenKept(view.id));
                let mut all = rooms
                    .map(|(number, _)| Action::OpenRooms(number))
                    .chain(views);
                self.focus = all.next().or(Some(Action::OpenChat));
            }
            Action::OpenKept(id) => self.open_kept(id),
            Action::OpenRooms(number) => {
                self.show(View::Automation);
                self.automation.leave_focus();
                self.automation.open_room_view(number);
            }
            Action::OpenChat if self.view == View::Chat => {
                self.before_menu = None;
                self.close_menu();
            }
            Action::OpenChat => self.leave_view(),
            Action::OpenDevices => self.show_devices(""),
            Action::OpenAutomation => {
                self.show(View::Automation);
                // Somebody may have left it at the page with all things.
                if !self.automation.shows_net() {
                    self.automation.leave_focus();
                    self.change_thing(ThingChange::Net(Step::ToNet));
                }
            }
            Action::OpenNow => {
                self.show(View::Automation);
                self.automation.leave_focus();
                self.change_thing(ThingChange::Net(Step::Now));
            }
            Action::OpenThings => {
                self.show(View::Automation);
                self.automation.leave_focus();
                self.change_thing(ThingChange::Net(Step::Things));
            }
            Action::ShowAlert => {
                self.automation.see_alert();
                self.automation.show_alerts();
                self.show(View::Automation);
            }
            Action::SeeAlert => self.automation.see_alert(),
            Action::OpenTasks => self.show(View::Tasks),
            Action::OpenMusic => self.open_music(),
            Action::OpenUpcycling => self.open_analysis(""),
            Action::SelectCell(index) => self.shown = Some(index),
            Action::Open(section) => self.open(section),
            Action::OpenModels => self.open(Section::Model),
            Action::OpenKeys => {
                self.open(Section::Model);
                self.setup.open_keys();
            }
            Action::CheckNetwork => self.run(Call::CheckNetwork, true),
            Action::EndCell(index) if self.restart_driver(index) => {}
            Action::EndCell(index) => {
                let request = ToManager::EndCell(index as u8);
                self.effects.push(Effect::Manager(request));
            }
            Action::Crash => self.effects.push(Effect::Crash),
            Action::Write => {
                self.editor.point(&mut self.fonts, self.pointer);
                self.leave_focus();
                self.focus = self.field();
            }
            Action::Nothing => {}
            Action::Build => {
                self.builds = !self.builds;
                self.focus = None;
            }
            Action::OpenView(message) => self.open_view(message),
            Action::TryAgain => self.try_again(false),
            Action::BuildAnyway => self.try_again(true),
            Action::BackToChat if self.is_afar() => self.lead_back(View::Devices),
            Action::BackToChat => self.leave_view(),
            Action::OpenChange => self.toggle_change(),
            Action::RepairView => self.repair_view(),
            Action::ToggleLine => self.toggle_line(),
            Action::ToggleFull => self.toggle_full(),
            Action::AnswerInstead => {
                self.focus = None;
                self.answer_instead();
            }
            Action::ShareView(message) => self.share_view(message),
            Action::ChooseOffer(index) => self.choose_offer(index),
            Action::ShowOffer(index) => self.show_page(Page::Offer(index)),
            Action::ChoosePart(offer, part) => self.choose_part(offer, part),
            Action::ShowPart(offer, part) => self.show_page(Page::Part(offer, part)),
            Action::BackToOffers => _ = self.leave_page(),
            Action::Share => self.share(),
            Action::Agree | Action::AskHere | Action::AllowNothing | Action::Device(_)
                if self.is_card_new() => {}
            Action::Device(act) => self.act_on_arrival(act),
            Action::Agree if self.waits_for_a_hand(Deed::Chat(action)) => {}
            Action::Agree if self.question == Some(Question::Automation) => {
                self.question = None;
                self.focus = None;
                self.answer_automation(true);
            }
            Action::Agree if self.question == Some(Question::Group) => self.agree_to_group(),
            Action::Agree if self.question == Some(Question::Remote) => {
                self.answer_manager(true);
            }
            Action::Agree if self.question == Some(Question::Device) => self.agree_to_arrival(),
            Action::Agree => match self.question {
                Some(Question::Part(part)) => self.agree_to_part(part),
                _ => self.agree(),
            },
            Action::OpenAgain => self.open_again(),
            Action::FollowMove => self.follow_move(),
            Action::PreviousPage => self.previous_page(),
            Action::AskForFiles => self.ask_for_files(),
            Action::ToggleScripts => self.toggle_scripts(),
            Action::ToggleCookies => self.toggle_cookies(),
            Action::ToggleRealSize => self.toggle_real_size(),
            Action::AskHere => self.allow_less(Choice::Ask),
            Action::AllowNothing => self.allow_less(Choice::Never),
        }
    }

    /// Asks the user first where the action needs it.
    pub(crate) fn request(&mut self, call: Call, by_user: bool) {
        self.model_wants = false;
        let asks = match call.consent() {
            Consent::Never => false,
            Consent::ForOthers => !by_user,
            Consent::Always => true,
        };
        if asks {
            self.note_order(call);
            self.question = Some(Question::Call(call));
            self.focus = Some(Action::Cancel);
        } else {
            self.run(call, false);
        }
    }

    /// The one place where actions happen, whoever asked for them. With `agreed`,
    /// a person pressed a button for exactly this.
    fn run(&mut self, call: Call, agreed: bool) {
        if self.question.take().is_some() {
            self.focus = None;
        }
        if let Call::Do(id) = call {
            self.begin_job(id);
        }
        self.setup.run(call);
        match call {
            Call::SetKeyboard(_)
            | Call::SetTimeZone(Some(_))
            | Call::Set(..)
            | Call::Undo
            | Call::Do(_) => {}
            Call::OpenPage(page) => self.lead_to(page),
            Call::Choose(id) => self.choose(id),
            Call::SetTimeZone(None) => self.open_zones(""),
            Call::SetAddress(_) | Call::CheckNetwork => self.open(Section::Network),
            Call::FindModels(_) => {
                let is_open = self.view == View::Setup && self.setup.section() == Section::Model;
                self.show(View::Setup);
                if !is_open {
                    self.setup.open_search();
                }
            }
            Call::OpenSettings => self.open(Section::Keyboard),
            Call::ShowHardware => self.open(Section::Hardware),
            Call::MakeTool => self.make_tool(),
            // Only an answer says more about them, and they happen there.
            Call::OpenView
            | Call::UseView
            | Call::ChangeView
            | Call::MakeAutomation
            | Call::ChangeAutomation
            | Call::RemoveAutomation
            | Call::ChangeRooms => {}
            Call::ShowDevices => {
                let asked = self.asked.clone();
                self.show_devices(&asked);
            }
            Call::ReadDevice(function) => self.order(function, None, agreed),
            Call::SwitchDevice(function, on) => self.order(function, Some(on), agreed),
            Call::ShowCamera => self.show_camera(),
            Call::Restart => {
                // Nobody is here then to join a Wi-Fi again.
                let restart = match self.is_from_afar() {
                    true => ToManager::RestartFromAfar,
                    false => ToManager::Restart,
                };
                self.effects.push(Effect::Manager(restart));
            }
            Call::ShutDown => self.effects.push(Effect::Manager(ToManager::ShutDown)),
        }
    }

    fn open_zones(&mut self, typed: &str) {
        self.show(View::Setup);
        self.setup.open_zones(typed);
    }

    fn send(&mut self) {
        self.proposal = None;
        let text = self.editor.text();
        if self.line.changes
            && let View::Made(of) = self.view
        {
            if self.can_send() {
                self.editor.clear();
                self.line.changes = false;
                self.ask_view(text.trim().to_string(), Some(of), false);
            }
        } else if self.builds {
            if self.can_send() {
                self.editor.clear();
                self.ask_view(text.trim().to_string(), None, false);
            }
        } else if self.asks_to_update(&text) {
            // The page has the button, so nothing is installed by mistake.
            self.editor.clear();
            self.show_devices(&text);
        } else if let Some(computer) = self.asks_for_screen(&text) {
            self.editor.clear();
            self.show_computer(computer);
        } else if self.asks_for_devices(&text) {
            self.editor.clear();
            self.show_devices("");
        } else if let Some(order) = self.device_order(&text) {
            match order {
                Ok(call @ Call::SwitchDevice(function, _)) => {
                    self.editor.clear();
                    self.answers_order = None;
                    let is_harmless = self.is_harmless(&function);
                    self.hint = is_harmless.then(|| (sentence(call, true), false));
                    self.request(call, is_harmless);
                }
                Ok(_) => {}
                Err(problem) => self.hint = Some((problem, true)),
            }
        } else if self.order_second_name(&text) || self.order_rooms(&text) || self.order_plan(&text)
        {
        } else if let Some(device) = upcycling::wish(&text) {
            self.editor.clear();
            self.open_analysis(device);
        } else if let Some(view) = self.own_view(&text) {
            self.editor.clear();
            self.act(view);
        } else if let Some(action) = command(&text) {
            self.editor.clear();
            self.act(action);
            if let Action::Run(call @ Call::SetKeyboard(_)) = action {
                self.hint = Some((sentence(call, true), false));
            }
        } else if let Some(view) = self.view_named(&text) {
            self.editor.clear();
            self.act(view);
        } else if let Some(wish) = self.music_wish(&text) {
            self.editor.clear();
            self.follow_music(&wish);
        } else if self.follow_order(&text) {
        } else if let Some(is_on) = wanted_camera(&text) {
            self.order_camera(is_on);
        } else if let Some(address) = web::typed(&text) {
            self.open_address(address);
        } else if wish::asks_for_time(&text) {
            self.editor.clear();
            let time = self.setup.clock.sentence();
            let is_unknown = time.is_none();
            let time = time.unwrap_or("EvolOS does not know the time yet.".into());
            self.hint = Some((time, is_unknown));
        } else if let Some(wish) = clock::wish(&text) {
            self.editor.clear();
            match wish {
                clock::Wish::Use(zone) => {
                    self.setup.set_zone(zone);
                    let time = self.setup.clock.sentence();
                    let text = time.unwrap_or(format!("The time zone is {} now.", zone.city()));
                    self.hint = Some((text, false));
                }
                clock::Wish::Search(typed) => {
                    self.open_zones(&typed);
                }
            }
        } else if let Some(wish) = network::wish(&text) {
            match wish {
                network::Wish::Use(addressing) => {
                    self.editor.clear();
                    self.request(Call::SetAddress(addressing), true);
                }
                network::Wish::Unclear => {
                    let hint = format!("Write it like this: {}", network::EXAMPLE);
                    self.hint = Some((hint, true));
                }
            }
        } else if let Some(wish) = models::wish(&text) {
            match wish {
                models::Wish::Find(computer) => {
                    self.editor.clear();
                    self.request(Call::FindModels(computer), true);
                }
                models::Wish::Unclear => {
                    let hint = "Models have to be in your own network. Write it like this: ";
                    self.hint = Some((format!("{hint}{}", models::EXAMPLE), true));
                }
            }
        } else if let Some(view) = self.view_meant(&text) {
            self.editor.clear();
            self.act(view);
        } else if self.tells_analysis(&text) {
            self.editor.clear();
        } else if self.is_analysis_busy() && !self.editor.is_blank() {
            let hint = "The model is not done yet. Say it as soon as it has an answer.";
            self.hint = Some((hint.into(), false));
        } else if self.can_send() {
            self.editor.clear();
            let text = text.trim().to_string();
            if self.is_about_net(&text) {
                self.ask(text, false);
            } else if is_wish_for_view(&text) {
                self.ask_view(text, None, false);
            } else if let View::Made(of) = self.view
                && !matches!(of, Origin::Camera | Origin::Remote(_))
                && is_wish_for_change(&text)
            {
                self.ask_view(text, Some(of), false);
            } else {
                self.ask(text, false);
            }
        }
        if !self.editor.is_blank() && self.hint.is_none() && self.is_model_coming() {
            self.sends_when_ready = true;
            let hint = "EvolOS sends your message as soon as the model is ready.";
            self.hint = Some((hint.into(), false));
        }
        let is_without = matches!(self.model, Model::Unavailable(_));
        if !self.editor.is_blank()
            && self.hint.is_none()
            && is_without
            && self.view == View::Automation
        {
            self.hint = Some((crate::automation::NOT_SIMPLE.into(), true));
        }
    }

    /// Many people build a view with the name "Tasks" or "My things". Theirs comes first,
    /// and the menu still leads to those of EvolOS.
    fn own_view(&self, text: &str) -> Option<Action> {
        let is_meant = matches!(command(text), Some(Action::OpenTasks | Action::OpenThings));
        is_meant.then(|| self.view_named(text)).flatten()
    }
}

/// Fixed words work without the model, which could misunderstand them.
fn command(text: &str) -> Option<Action> {
    let plain: String = text
        .chars()
        .filter(|letter| letter.is_alphanumeric() || *letter == ' ')
        .flat_map(char::to_lowercase)
        .collect();
    match plain.trim() {
        "shut down" | "shutdown" | "power off" | "restart" | "reboot" => Some(Action::Power),
        "new chat" => Some(Action::NewChat),
        "cells" | "show cells" => Some(Action::ToggleCells),
        "views"
        | "my views"
        | "show views"
        | "show my views"
        | "which views do i have"
        | "what views do i have" => Some(Action::ShowViews),
        "settings" | "open settings" | "show settings" | "setup" | "open setup" | "show setup" => {
            Some(Action::Run(Call::OpenSettings))
        }
        "hardware" | "show hardware" | "show devices" | "show drivers" | "about this pc" => {
            Some(Action::Run(Call::ShowHardware))
        }
        "automation"
        | "show automation"
        | "open automation"
        | "my automation"
        | "show my automation"
        | "automations"
        | "show automations"
        | "my automations"
        | "show my automations" => Some(Action::OpenAutomation),
        "things" | "show things" | "my things" | "show my things" | "show all my things" => {
            Some(Action::OpenThings)
        }
        "tasks" | "show tasks" | "open tasks" | "my tasks" | "show my tasks" => {
            Some(Action::OpenTasks)
        }
        "network" | "show network" | "wifi" | "wi fi" | "wlan" | "show wifi" | "show networks"
        | "connect to wifi" | "join wifi" => Some(Action::Open(Section::Network)),
        "models" | "show models" => Some(Action::Open(Section::Model)),
        "sound" | "show sound" | "volume" => Some(Action::Open(Section::Sound)),
        "install" | "parts" | "show parts" | "install parts" | "remove parts" => {
            Some(Action::Open(Section::Parts))
        }
        "sharing" | "show sharing" => Some(Action::Open(Section::Sharing)),
        "updates" | "show updates" => Some(Action::Open(Section::Updates)),
        "install evolos" | "disks" | "show disks" => Some(Action::Open(Section::Place)),
        "check network" | "check internet" => Some(Action::CheckNetwork),
        other => wanted_layout(other).map(|layout| Action::Run(Call::SetKeyboard(layout))),
    }
}

/// Understands "Switch keyboard to German", but no other text about keyboards.
fn wanted_layout(text: &str) -> Option<Layout> {
    const EXTRA: [&str; 9] = [
        "please", "switch", "change", "set", "use", "the", "my", "layout", "to",
    ];
    let mut words = text.split_whitespace().filter(|word| !EXTRA.contains(word));
    let (one, other) = (words.next()?, words.next()?);
    if words.next().is_some() {
        return None;
    }
    // On a German keyboard with the US layout, the Y key writes a Z.
    let language = match (one, other) {
        ("keyboard" | "kezboard", language) | (language, "keyboard" | "kezboard") => language,
        _ => return None,
    };
    match language {
        "german" | "germany" => Some(Layout::German),
        "us" | "english" | "american" => Some(Layout::Us),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::super::{Change, Request};
    use super::*;
    use crate::wish::tests::{online, time};
    use evolos_protocol::{
        Addressing, End, ModelEvent, ModelsRequest, NetworkRequest, SettingsRequest, keys,
    };
    use std::vec;

    #[test]
    fn switching_off_needs_a_confirmation() {
        let mut app = started();
        app.model(ModelEvent::Unavailable("no file".into()));
        write(&mut app, "shut down\n");
        assert_eq!(app.question, Some(Question::Power));
        press(&mut app, keys::ENTER);
        assert_eq!(app.question, None, "holding Enter must not confirm");
        assert_eq!(app.take_effects(), []);
        write(&mut app, "shut down\n");
        assert!(!is_shown(&mut app, Action::NewChat), "the card covers all");
        click(&mut app, Action::Run(Call::ShutDown));
        assert_eq!(app.take_effects(), [Effect::Manager(ToManager::ShutDown)]);
        for call in [Call::ShutDown, Call::Restart] {
            app.open(Section::Power);
            app.change(Change::Run(call));
            assert_eq!(app.question, Some(Question::Call(call)));
            press(&mut app, keys::ENTER);
            assert_eq!((app.question, app.take_effects()), (None, vec![]));
            assert_eq!(app.view, View::Setup);
        }
    }

    #[test]
    fn the_chat_switches_the_keyboard() {
        let mut app = started();
        app.model(ready(1));
        app.take_effects();
        write(&mut app, "switch keyboard to german\n");
        assert_eq!(app.setup.layout, Layout::German);
        assert_eq!(caused(&mut app), [], "the model is not asked");
        for text in ["Switch Kezboard to US!", "english keyboard layout, please"] {
            assert_eq!(
                command(text),
                Some(Action::Run(Call::SetKeyboard(Layout::Us))),
                "{text}"
            );
        }
        for text in [
            "keyboard",
            "german",
            "keyboard keyboard",
            "Switch keyboard to Klingon",
            "Is a German keyboard good?",
            "Do not use the German keyboard",
        ] {
            assert_eq!(command(text), None, "{text}");
        }
    }

    #[test]
    fn cells_can_be_restarted() {
        let mut app = started();
        click(&mut app, Action::ToggleCells);
        assert_eq!(app.shown, Some(1));
        assert!(is_shown(&mut app, Action::Crash));
        click(&mut app, Action::SelectCell(2));
        assert!(!is_shown(&mut app, Action::Crash));
        click(&mut app, Action::EndCell(2));
        let effect = Effect::Manager(ToManager::EndCell(2));
        assert_eq!(app.take_effects(), [effect]);
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.shown, None);
    }

    #[test]
    fn the_network_can_be_checked() {
        let mut app = started();
        let check = [Effect::Setup(Request::Network(NetworkRequest::Check))];
        click(&mut app, Action::Open(Section::Network));
        assert!(is_open(&app, Section::Network));
        app.setup.network = vec![online()];
        app.change(Change::CheckNetwork);
        assert_eq!(app.take_effects(), check);
        press(&mut app, keys::ESCAPE);
        write(&mut app, "network\n");
        assert!(is_open(&app, Section::Network));
        assert_eq!(app.take_effects(), []);
        press(&mut app, keys::ESCAPE);
        write(&mut app, "check network\n");
        assert_eq!(app.take_effects(), check);
        assert!(is_open(&app, Section::Network));
    }

    #[test]
    fn settings_need_a_confirmation_but_no_model() {
        let mut app = started();
        app.model(ModelEvent::Unavailable("no file".into()));
        enter(&mut app, network::EXAMPLE);
        assert_eq!(
            app.question,
            Some(Question::Call(Call::SetAddress(usual())))
        );
        press(&mut app, keys::ENTER);
        assert_eq!((app.question, app.take_effects()), (None, vec![]));
        enter(&mut app, network::EXAMPLE);
        click(&mut app, Action::Run(Call::SetAddress(usual())));
        assert_eq!(caused(&mut app), [set(usual())]);
        assert!(is_open(&app, Section::Network));

        app.setup.network_lost();
        app.setup.network_connected();
        assert_eq!(app.take_effects(), [set(usual())], "a new cell is told");
        app.change(Change::Run(AUTOMATIC));
        assert_eq!(caused(&mut app), [set(Addressing::Automatic)]);
    }

    #[test]
    fn wrong_settings_can_be_corrected() {
        let mut app = started();
        let wrong = "set address 192.168.1.500";
        enter(&mut app, wrong);
        assert_eq!(app.editor.text(), wrong);
        assert_eq!((app.question, app.take_effects()), (None, vec![]));
        assert!(app.status().0.contains(network::EXAMPLE) && app.status().1);
        press(&mut app, keys::BACKSPACE);
        assert!(!app.status().1);
        press(&mut app, keys::ENTER);
        assert!(matches!(app.question, Some(Question::Call(_))));
    }

    #[test]
    fn a_computer_is_asked_by_hand() {
        let mut app = started();
        app.setup.network = vec![online()];
        enter(&mut app, models::EXAMPLE);
        assert_eq!(app.take_effects(), [], "nobody is there to ask");
        assert!(is_open(&app, Section::Model));
        app.setup.models_connected();
        press(&mut app, keys::ESCAPE);
        enter(&mut app, "connect to 192.168.1.30:11434");
        let ask = ModelsRequest::Ask(SERVER.parse().unwrap());
        let ask = Effect::Setup(Request::Models(ask));
        assert_eq!(app.take_effects(), [allow(), ask]);
        press(&mut app, keys::ESCAPE);
        enter(&mut app, "connect to 203.0.113.7");
        assert!(app.status().0.contains(models::EXAMPLE));
        assert_eq!(app.take_effects(), []);
    }

    #[test]
    fn settings_open_at_the_right_place() {
        for (text, section) in [
            ("Open settings", Section::Keyboard),
            ("Hardware", Section::Hardware),
            ("Show models", Section::Model),
            ("Sound", Section::Sound),
            ("Sharing", Section::Sharing),
            ("Check for updates", Section::Updates),
            ("Set the time zone to USA", Section::Zone),
        ] {
            let mut app = started();
            enter(&mut app, text);
            assert!(is_open(&app, section), "{text}");
            assert!(app.editor.is_blank() && app.take_effects().is_empty());
        }
        let mut app = started();
        let open = r#"{"name": "open_settings", "arguments": {}}"#;
        exchange(&mut app, "Please open the settings", open, End::Finished);
        assert!(is_open(&app, Section::Keyboard));
        assert_eq!(app.messages[1].text, "Here are the settings.");
    }

    #[test]
    fn the_clock_answers_without_a_model() {
        let mut app = started();
        enter(&mut app, "What time is it?");
        assert!(app.status().1 && app.take_effects().is_empty());
        app.setup.clock.event(time());
        enter(&mut app, "What time is it?");
        let utc = "It is 15:04 UTC on Thursday, 24 December 2026.";
        assert_eq!(app.status(), (utc.into(), false));
        enter(&mut app, "Set the time zone to Berlin");
        let berlin = "It is 16:04 in Berlin on Thursday, 24 December 2026.";
        assert_eq!(app.status(), (berlin.into(), false));
        let saved = Effect::Setup(Request::Settings(SettingsRequest::Set {
            name: "zone".into(),
            value: "Europe/Berlin".into(),
        }));
        assert_eq!(app.take_effects(), [saved]);
        assert!(app.messages.is_empty());
    }
}
