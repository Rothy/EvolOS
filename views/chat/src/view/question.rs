//! The card that asks before something happens.

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use evolos_actions::{Call, Layout};
use evolos_elements::{
    content::Tone,
    flow::Flow,
    font::Face,
    paint::Rect,
    scene::{Button, Look},
    style::{BODY, BUTTON, HEADING, LINE, MARGIN, MUTED, RAISED, TEXT, VEIL},
};
use evolos_protocol::Addressing;
use evolos_setup::{install_text, install_title, network};
use evolos_system_parts::about;

use super::{Scene, draw_fact};
use crate::{
    app::{Action, App, Question},
    orders::texts_of,
    settings::agreed_to,
    things::card_of,
    web::Asked,
};

const REMOVABLE: &str = "You can remove it again in Setup, under Install.";

impl App {
    pub(super) fn draw_question(&mut self, scene: &mut Scene, whole: Rect, question: Question) {
        if matches!(question, Question::Share | Question::SignIn) {
            return self.draw_sharing(scene, question);
        }
        if question == Question::Automation {
            return self.draw_automation_question(scene);
        }
        if question == Question::Group {
            return self.draw_group_question(scene);
        }
        if question == Question::Remote {
            return self.draw_remote_question(scene);
        }
        if question == Question::Stopped {
            return self.draw_stopped(scene);
        }
        if question == Question::Device {
            return self.draw_arrival(scene);
        }
        let warnings = self.warnings(question);
        let width = 440.min(whole.width - 2 * MARGIN).max(1);
        let facts = match question {
            Question::Call(Call::SetAddress(Addressing::Fixed {
                address,
                router,
                names,
            })) => {
                let text =
                    |ip: Option<core::net::Ipv4Addr>| ip.map_or("none".into(), |ip| ip.to_string());
                vec![
                    ("Address", network::address(address)),
                    ("Router", text(router)),
                    ("Names", text(names)),
                ]
            }
            Question::Call(Call::SwitchDevice(function, _)) => {
                let mut facts = vec![("Name", function.name.as_str().to_string())];
                if let Some((device, about)) = self.facts_of_order(&function) {
                    facts.push(("Device", device.into()));
                    facts.extend((!about.is_empty()).then(|| ("Connected", about.into())));
                }
                facts
            }
            Question::Call(Call::Choose(_)) => {
                let named = self.named.iter();
                named.map(|named| ("Name", named.name.clone())).collect()
            }
            _ => vec![],
        };
        // Texts of any length.
        let (long_title, long_text) = match (question, &self.web.asked) {
            (Question::Sites, Some(asked)) => asked.words(),
            (Question::Part(part), _) => {
                let text = about(part).choice.as_ref().map_or("", install_text);
                (install_title(part), format!("{text} {REMOVABLE}"))
            }
            _ => (String::new(), String::new()),
        };
        let is_for_files = self.web.asked.as_ref().is_some_and(Asked::is_for_files);
        let is_to_send = self.web.asked.as_ref().is_some_and(Asked::is_to_send);
        let height = if !long_text.is_empty() {
            let text = scene.measure(|scene| {
                let place = (0, 0);
                scene.paragraph(place, BODY, Face::Regular, MUTED, &long_text, width - 48)
            });
            62 + text + 24 + BUTTON + 24
        } else if facts.is_empty() {
            190
        } else {
            216
        };
        let card = Rect::new(
            (whole.width - width) / 2,
            (whole.height - height) / 2,
            width,
            height,
        );
        let left = card.x + 24;
        let cancel = (Action::Cancel, "Cancel", Look::Outlined);
        let forgets = "The conversation is not saved.";
        let restart = (Action::Run(Call::Restart), "Restart");
        let shut_down = (Action::Run(Call::ShutDown), "Shut down", Look::Strong);
        let value;
        let (title, text, buttons) = match question {
            Question::Power => (
                "Shut down or restart?",
                forgets,
                vec![shut_down, (restart.0, restart.1, Look::Outlined), cancel],
            ),
            Question::NewChat => (
                "Start a new chat?",
                forgets,
                vec![(Action::ForgetChat, "New chat", Look::Strong), cancel],
            ),
            Question::Call(call) => {
                let use_it = (Action::Run(call), "Use it", Look::Strong);
                value = agreed_to(call);
                let (title, text, button) = match call {
                    Call::Restart => (
                        "Restart this PC?",
                        forgets,
                        (restart.0, restart.1, Look::Strong),
                    ),
                    Call::ShutDown => ("Shut down this PC?", forgets, shut_down),
                    Call::SetTimeZone(zone) => (
                        "Use this time zone?",
                        zone.map_or("", |zone| zone.name),
                        use_it,
                    ),
                    Call::SetAddress(Addressing::Automatic) => (
                        "Use an automatic address?",
                        "Your network then assigns it.",
                        use_it,
                    ),
                    Call::SetAddress(_) => ("Use this address?", "", use_it),
                    Call::FindModels(_) => (
                        "Look for models?",
                        "This PC then asks the computers in your network which models they have.",
                        (Action::Run(call), "Look", Look::Strong),
                    ),
                    Call::CheckNetwork => ("Check the network?", "", use_it),
                    Call::OpenPage(page) => ("Open this page?", page.page().title, use_it),
                    Call::Do(id) => {
                        let texts = texts_of(id);
                        let button = (Action::Run(call), texts.button, Look::Strong);
                        (texts.question, texts.note, button)
                    }
                    Call::Choose(id) => {
                        let (title, label) = card_of(id);
                        (title, "", (Action::Run(call), label, Look::Strong))
                    }
                    Call::Set(..) => ("Change this setting?", value.as_str(), use_it),
                    Call::Undo => ("Take the last change back?", "", use_it),
                    Call::MakeTool => ("Make a tool?", "", use_it),
                    Call::OpenView => ("Open this view?", "", use_it),
                    Call::UseView => ("Use this view?", "", use_it),
                    Call::ChangeView => ("Change this view?", "", use_it),
                    Call::MakeAutomation => ("Propose this automation?", "", use_it),
                    Call::ChangeAutomation => ("Change this automation?", "", use_it),
                    Call::ChangeRooms => ("Change this view?", "", use_it),
                    Call::RemoveAutomation => ("Remove this automation?", "", use_it),
                    Call::OpenSettings => ("Open the settings?", "", use_it),
                    Call::ShowHardware => ("Show the hardware?", "", use_it),
                    Call::ShowDevices => ("Show your devices?", "", use_it),
                    Call::ShowCamera => (
                        "Open the camera?",
                        "Only you see the picture. Nothing is stored or sent.",
                        (Action::Run(call), "Open camera", Look::Strong),
                    ),
                    Call::ReadDevice(_) => ("Measure this?", "", use_it),
                    Call::SwitchDevice(_, true) => (
                        "Switch this on?",
                        "",
                        (Action::Run(call), "Switch on", Look::Strong),
                    ),
                    Call::SwitchDevice(_, false) => (
                        "Switch this off?",
                        "",
                        (Action::Run(call), "Switch off", Look::Strong),
                    ),
                    Call::SetKeyboard(layout) => (
                        "Switch the keyboard?",
                        match layout {
                            Layout::Us => "The layout becomes US.",
                            Layout::German => "The layout becomes German.",
                        },
                        use_it,
                    ),
                };
                (title, text, vec![button, cancel])
            }
            Question::Sites => {
                let label = match (is_for_files, is_to_send) {
                    (true, _) => "Load them",
                    (_, true) => "Send",
                    _ => "Open",
                };
                let agree = (Action::Agree, label, Look::Strong);
                (&long_title[..], &long_text[..], vec![agree, cancel])
            }
            Question::Part(_) => {
                let agree = (Action::Agree, "Install", Look::Strong);
                (&long_title[..], &long_text[..], vec![agree, cancel])
            }
            Question::Share
            | Question::SignIn
            | Question::Automation
            | Question::Group
            | Question::Remote
            | Question::Stopped
            | Question::Device => return,
        };
        if !warnings.is_empty() {
            let facts: Vec<_> = facts.iter().map(|(name, it)| (*name, &it[..])).collect();
            // In the same order as without a warning, because that can come at any time.
            let buttons: Vec<_> = buttons
                .into_iter()
                .map(|(action, label, look)| Button::new(Some(action), label, look))
                .collect();
            let mut scroll = core::mem::take(&mut self.sharing.scroll);
            scene.dialog(title, &mut scroll, |scene, at| {
                let mut flow = Flow::new(at);
                if !text.is_empty() {
                    flow.add(|at| scene.body(at, text));
                }
                if !facts.is_empty() {
                    flow.add(|at| scene.facts(at, &facts));
                }
                for text in &warnings {
                    flow.add(|at| scene.alert(at, Tone::Warning, "", text));
                }
                flow.add(|at| scene.buttons(at, &buttons));
                flow.height()
            });
            self.sharing.scroll = scroll;
            return;
        }
        scene.fill(whole, 0, VEIL);
        scene.fill(card, 16, RAISED);
        scene.outline(card, 16, LINE, 1);
        let place = (left, card.y + 20);
        scene.text(place, HEADING, Face::Bold, TEXT, title);
        let mut y = card.y + 62;
        for (name, value) in facts {
            y += draw_fact(scene, (left, y), width - 48, name, &value);
        }
        scene.paragraph(
            (left, card.y + 62),
            BODY,
            Face::Regular,
            MUTED,
            text,
            width - 48,
        );
        let y = card.bottom() - 24 - BUTTON;
        let mut x = left;
        for (action, label, look) in buttons {
            x += scene.button((x, y), action, label, look) + 10;
        }
    }
}
