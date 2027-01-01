//! How the AI gets to what the buttons do. The views say it for theirs.

use evolos_actions::{JobId, Reach, buttons};

use crate::{app::Action, arriving::Act, unlock};

buttons!(Action {
    Reach::Inside => Run(_), Device(_);
    Reach::Picture => Send, Stop, Cancel, Starter(_), Latest, ClosePanel, SelectCell(_), Write,
        Nothing, BackToChat, OpenChange, ToggleLine, ToggleFull, AnswerInstead, OpenChat,
        ShowOffer(_), ShowPart(..), BackToOffers, ToggleRealSize, PreviousPage;
    Reach::Action("shut_down") => Power;
    Reach::Action("check_network") => CheckNetwork;
    Reach::Action("make_tool") => Build, TryAgain;
    Reach::Action("choose") => EndCell(_);
    Reach::Action("change_view") => RepairView;
    Reach::Action("open_view") => OpenView(_), OpenKept(_), OpenRooms(_);
    Reach::Action("show_devices") => OpenDevices;
    // They answer an open question, say that the person saw something, give something away, or
    // decide what a page or another computer may do.
    Reach::Person => ForgetChat, Agree, ShareView(_), ChooseOffer(_), ChoosePart(..), Share,
        AskForFiles, ToggleScripts, ToggleCookies, FollowMove, SeeAlert, AskHere, AllowNothing;
    Reach::Action("open_page") => Open(_), OpenModels, OpenKeys, OpenAutomation, OpenNow, OpenThings,
        OpenTasks, OpenMusic, OpenUpcycling, ShowViews, ToggleCells;
    Reach::Job(JobId::NewChat) => NewChat;
    Reach::Job(JobId::CrashChat) => Crash;
    Reach::Job(JobId::OpenAgain) => OpenAgain;
    Reach::Missing => BuildAnyway, ShowAlert;
});

buttons!(Act {
    Reach::Picture => Type, Write(_), Keeper;
    // While the card asks, nobody can write to the chat, and it waits for an answer.
    Reach::Person => Unlock, OtherWifi, Choose(_), Group(_);
    Reach::Action("choose") => Show;
    Reach::Action("open_page") => Save;
    Reach::Job(JobId::ShowDevicesWifi) => Rules;
    Reach::Job(JobId::StopPairing) => Stop;
});

// The AI starts after this page.
buttons!(unlock::Action {
    Reach::Picture => Write;
    Reach::Action("set_keyboard") => SwitchKeyboard;
    Reach::Person => Open, Continue;
});

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_actions::{Buttons, is_action};
    use std::vec::Vec;

    fn all() -> Vec<(&'static str, &'static str, Reach)> {
        fn of<B: Buttons>(view: &'static str) -> Vec<(&'static str, &'static str, Reach)> {
            let all = B::ALL.iter();
            all.map(|&(name, reach)| (view, name, reach)).collect()
        }
        [
            of::<Action>("chat"),
            of::<Act>("a new device"),
            of::<unlock::Action>("unlock"),
            of::<evolos_setup::Action>("setup"),
            of::<evolos_analysis_view::Action>("analysis"),
            of::<evolos_automation_view::Action>("automation"),
            of::<evolos_automation_view::GroupStep>("groups"),
            of::<evolos_automation_view::net::Step>("net"),
            of::<evolos_automation_view::net::DraftStep>("a new automation"),
            of::<evolos_automation_view::net::EditStep>("a new net"),
            of::<evolos_devices_view::Action>("devices"),
            of::<evolos_devices_view::WifiAct>("Wi-Fi of devices"),
            of::<evolos_player_view::Action>("music"),
            of::<evolos_tasks_view::Action>("tasks"),
            of::<evolos_workshop_view::Action>("workshop"),
        ]
        .concat()
    }

    /// What the AI cannot do yet. Lower the number when something works. A new button that the
    /// AI cannot reach needs a good reason, see ADR 0079.
    /// The last one that was added installs and removes a part of EvolOS. The AI gets it with
    /// step 2 of ADR 0080.
    const MISSING: usize = 37;

    #[test]
    fn the_ai_loses_no_ability() {
        let missing: Vec<_> = all()
            .into_iter()
            .filter(|(.., reach)| *reach == Reach::Missing)
            .map(|(view, name, _)| (view, name))
            .collect();
        assert_eq!(missing.len(), MISSING, "{missing:?}");
    }

    #[test]
    fn every_way_leads_somewhere() {
        for (view, name, reach) in all() {
            if let Reach::Action(action) = reach {
                assert!(is_action(action), "{view}: {name} names {action}");
            }
        }
    }
}
