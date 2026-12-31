//! What the page "Wi-Fi" and its dialogs say, in whole sentences. Names go into them
//! without the letters that could change the text around them.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_device::NetworkProblem;
use evolos_protocol::{DeviceProblem, MoveEnd, MoveState};

use crate::words::{explain, plain, span};

pub(super) const TITLE: &str = "Wi-Fi of your devices";
pub(super) const ALL: &str = "All devices";
pub(super) const NOT_READ: &str = "EvolOS has not read the Wi-Fi of your devices yet.";
pub(super) const HIDDEN: &str = "The names of the Wi-Fi networks are not in this picture.";
pub(super) const NO_RULE: &str = "No Wi-Fi is chosen for them yet, so they stay where they are.";
pub(super) const NO_DEVICES: &str = "You have no devices yet. Choose their Wi-Fi now, and each new \
                                     one gets it with a single yes.";
pub(super) const NO_ONE: &str = "No device uses this now.";
pub(super) const NEW_ROUTER: &str = "Do you have a new router?";
pub(super) const OLD_NAME: &str = "Give it the name and the password of the old one. Then nothing \
                                   changes for your devices.";
pub(super) const NEW_PASSWORD: &str = "A new password for the same Wi-Fi cannot reach them over \
                                       the network. Plug each device in once, and say yes on the \
                                       card that appears.";
pub(super) const KEEP_OLD_ON: &str = "Leave the old Wi-Fi on until all are there.";
pub(super) const OTHERS_AWAY: &str = "Each of the others moves once EvolOS reaches it and no device \
                                      gets new firmware.";
pub(super) const HIDDEN_LETTERS: &str = "This name has a letter or a space which nobody can see. \
                                         EvolOS does not use it for all devices or a group.";

pub(super) const KEYS_ARE_SILENT: &str = "EvolOS got no answer about the password. Try again in a \
                                          moment.";
pub(super) const KEYS_ARE_COMING: &str = "EvolOS is still looking for your file of keys.";
pub(super) const KEYS_ARE_OPENING: &str = "Opening your keys. This takes a few seconds.";
pub(super) const WRONG_PASSPHRASE: &str = "That passphrase does not open your keys. Try again.";
pub(super) const UNLOCK: &str = "The Wi-Fi is in your file of keys. Open it with your passphrase.";
pub(super) const UNREADABLE: &str = "EvolOS cannot read your file of keys. Type the Wi-Fi once.";
pub(super) const NEEDS_PASSWORD: &str = "Type the password, too. EvolOS moves devices only to a \
                                         Wi-Fi with a password.";
pub(super) const OTHER_MOVE: &str = "Other devices are moving to another Wi-Fi. Wait for them, or \
                                     stop it first.";
pub(super) const CHOOSE: &str = "Your devices use only 2.4 GHz.";
pub(super) const CHOOSE_GROUP: &str = "All devices with this tag get a Wi-Fi of their own.";
pub(super) const NO_GROUPS: &str = "A group is a tag, such as \"Room: Garage\". Open a device in \
                                    the list and add one. Then choose it here.";
pub(super) const FULL: &str = "There is no room for another group. Remove the Wi-Fi of one first.";
pub(super) const OLD_MANAGERS: &str = "Install the newest EvolOS on every computer of your unit \
                                       first. An older one cannot keep a copy of your devices any \
                                       more.";
pub(super) const SAVES: &str = "EvolOS saves the password in your file of keys once a device has \
                                joined.";
pub(super) const SAVES_LATER: &str = "EvolOS keeps the password for your devices, and saves it \
                                      once your keys are open.";
pub(super) const FORGETS: &str = "EvolOS keeps the password for your devices until you switch this \
                                  PC off.";

/// The title of a rule. No place means all devices.
pub(super) fn title(place: Option<&str>, network: &str) -> String {
    let (place, network) = (plain(place.unwrap_or(ALL)), plain(network));
    format!("{place}: {network}")
}

pub(super) fn are_in(there: usize, all: usize) -> String {
    match there {
        1 => format!("1 of {all} is in it"),
        _ => format!("{there} of {all} are in it"),
    }
}

/// The same without a chance to look, because the computer that keeps the list is away.
pub(super) fn is_for(all: usize) -> String {
    match all {
        1 => "1 device uses it.".into(),
        _ => format!("{all} devices use it."),
    }
}

pub(super) fn move_others(others: usize, there: usize) -> String {
    match (others, there) {
        (1, 0) => "Move it".into(),
        (_, 0) => "Move them".into(),
        (1, _) => "Move the other one".into(),
        _ => format!("Move the other {others}"),
    }
}

/// All names, or as many as fit into a few lines.
pub(super) fn names<'a>(all: impl IntoIterator<Item = &'a str>, most: usize) -> String {
    let all: Vec<String> = all.into_iter().map(plain).collect();
    // To say that one more is missing takes as much room as its name.
    if all.len() <= most.saturating_add(1) {
        return all.join(", ");
    }
    let more = all.len() - most;
    let shown = all[..most].join(", ");
    format!("{shown} and {more} more")
}

pub(super) fn not_there(names: &str) -> String {
    format!("Not there yet: {names}.")
}

pub(super) fn not_heard(count: usize) -> String {
    match count {
        1 => "EvolOS has not heard from one of them yet.".into(),
        _ => format!("EvolOS has not heard from {count} of them yet."),
    }
}

/// Nobody reaches them, for example because the router is a new one.
pub(super) fn never_heard(count: usize, names: &str) -> String {
    match count {
        1 => format!(
            "EvolOS has not heard from {names} yet. Is it switched on? If its old Wi-Fi is gone, \
             plug it in over USB, and say yes on the card that appears."
        ),
        _ => format!(
            "EvolOS has not heard from these yet: {names}. Are they switched on? If their old \
             Wi-Fi is gone, plug each one in over USB, and say yes on the card that appears."
        ),
    }
}

/// They were there when they said so last.
pub(super) fn not_reached(count: usize, names: &str) -> String {
    match count {
        1 => format!(
            "EvolOS does not reach {names} now. Is it switched on? If the Wi-Fi has a new \
             password, plug it in over USB once, or give the router the old password."
        ),
        _ => format!(
            "EvolOS does not reach these now: {names}. Are they switched on? If the Wi-Fi has a \
             new password, plug each one in over USB once, or give the router the old password."
        ),
    }
}

pub(super) fn too_old(count: usize, names: &str) -> String {
    match count {
        1 => format!("{names} stays where it is until it has newer firmware, see its page."),
        _ => format!(
            "These stay where they are until they have newer firmware, see their pages: {names}."
        ),
    }
}

/// Their firmware is too old as well, but nobody can install another one now.
pub(super) fn is_stranded(count: usize, names: &str) -> String {
    match count {
        1 => format!(
            "EvolOS does not reach {names} now. Is it switched on? If its old Wi-Fi is gone, plug \
             it in over USB, and say yes on the card that appears. To move without a cable, it \
             needs newer firmware."
        ),
        _ => format!(
            "EvolOS does not reach these now: {names}. Are they switched on? If their old Wi-Fi \
             is gone, plug each one in over USB, and say yes on the card that appears. To move \
             without a cable, they need newer firmware."
        ),
    }
}

pub(super) fn is_blind(count: usize, names: &str) -> String {
    match count {
        1 => format!("{names} stays where it is. Turn on \"Observe\" on its page to move it."),
        _ => format!("These stay where they are until you turn on \"Observe\" for them: {names}."),
    }
}

/// Why a device is not there, and what helps. Empty if another sentence says it.
pub(super) fn reason(name: &str, network: &str, state: &MoveState) -> String {
    let (name, network) = (plain(name), plain(network));
    match state {
        MoveState::Still | MoveState::Waits | MoveState::Tries => String::new(),
        MoveState::Failed(NetworkProblem::NotFound) => format!(
            "{name} does not find \"{network}\" and is in its old Wi-Fi again. Devices use only \
             2.4 GHz."
        ),
        MoveState::Failed(NetworkProblem::Password) => format!(
            "\"{network}\" did not take the password from {name}. It is in its old Wi-Fi again."
        ),
        MoveState::Failed(NetworkProblem::NoAddress) => format!(
            "{name} got no address in \"{network}\" and is in its old Wi-Fi again. Look at the \
             router."
        ),
        MoveState::Failed(NetworkProblem::NotSaved) => {
            format!("{name} could not save \"{network}\" and is in its old Wi-Fi again.")
        }
        MoveState::Failed(
            NetworkProblem::Silent | NetworkProblem::Other | NetworkProblem::Reason(_),
        ) => format!(
            "{name} could not join \"{network}\" and is in its old Wi-Fi again. Move it closer to \
             the router."
        ),
        // Another rule can count for it since then.
        MoveState::Away => format!(
            "EvolOS has not reached {name} since it got another Wi-Fi. If it does not come back, \
             plug it in over USB."
        ),
        MoveState::NotMoved(DeviceProblem::OldFirmware | DeviceProblem::Missing(_)) => {
            String::new()
        }
        MoveState::NotMoved(DeviceProblem::Unconfirmed) => {
            format!("{name} is still in its old Wi-Fi and does not say why.")
        }
        MoveState::NotMoved(problem) => {
            let why = explain(problem);
            format!("{name} was not moved. {why}")
        }
    }
}

/// How the last move ended. Empty if the devices themselves say enough.
pub(super) fn end(end: MoveEnd, network: &str, all: u16, name: &str) -> String {
    let (name, network) = (plain(name), plain(network));
    match end {
        MoveEnd::Done => String::new(),
        MoveEnd::First(_) if all <= 1 => String::new(),
        // Somebody at another computer of the unit can do it, too.
        MoveEnd::Stopped if all <= 1 => "The move was stopped.".into(),
        MoveEnd::Stopped => "The move was stopped. The others stay where they are.".into(),
        MoveEnd::NoPassword => format!(
            "EvolOS had no password for \"{network}\" any more, so the move ended. Start it again."
        ),
        MoveEnd::Unreachable if all <= 1 => {
            "EvolOS did not reach it, so it was not moved. Is it switched on, and is its old Wi-Fi \
             still on? If that is gone, plug it in over USB, and say yes on the card that appears."
                .into()
        }
        // Some can be there already, or somebody brings one there after this with the cable.
        MoveEnd::Unreachable => {
            "EvolOS reached none of the missing ones, so none was moved. Are they switched on, and \
             is their old Wi-Fi still on? If that is gone, plug them in one after the other, and \
             say yes on the card that appears."
                .into()
        }
        MoveEnd::First(_) => {
            format!(
                "{name} went first and did not get there, so no other device was moved after it."
            )
        }
        MoveEnd::Password(_) => {
            format!("The password was wrong for {name}, so no other device was moved after it.")
        }
        MoveEnd::Lost(_) => format!(
            "EvolOS does not reach {name} any more, and it is not the only one. So no other \
             device was moved after it."
        ),
        MoveEnd::Replaced => "The move ended when the list of your devices went to another \
                              computer. Start it again."
            .into(),
    }
}

pub(super) fn moving_to(network: &str) -> String {
    let network = plain(network);
    format!("Moving to \"{network}\"")
}

pub(super) fn are_there(done: u16, all: u16) -> String {
    match done {
        1 => format!("1 of {all} is there"),
        _ => format!("{done} of {all} are there"),
    }
}

pub(super) fn is_next(name: &str) -> String {
    let name = plain(name);
    format!("{name} is next.")
}

/// Another sentence can say how long it takes.
pub(super) fn changes_now(name: &str, has_time: bool) -> String {
    let name = plain(name);
    match has_time {
        true => format!("{name} changes its Wi-Fi now."),
        false => format!("{name} changes its Wi-Fi now. This can take some minutes."),
    }
}

/// While a new move waits for a device of the last one.
pub(super) fn is_before(name: &str) -> String {
    let name = plain(name);
    format!(
        "First, EvolOS waits for {name}, which it told before the last move was stopped. This can \
         take up to 8 minutes."
    )
}

/// After a stop.
pub(super) fn can_still_go(name: &str) -> String {
    let name = plain(name);
    format!(
        "{name} was told before the move was stopped, so it can still change its Wi-Fi. This can \
         take up to 8 minutes."
    )
}

/// `is_all`: no other device waits until EvolOS reaches it.
pub(super) fn time_left(left: Duration, is_all: bool) -> String {
    let time = span(left.as_secs());
    match (left.as_secs(), is_all) {
        (0..60, true) => "Less than a minute left.".into(),
        (0..60, false) => "Less than a minute left for those that EvolOS reaches now.".into(),
        (_, true) => format!("About {time} left."),
        (_, false) => format!("About {time} left for those that EvolOS reaches now."),
    }
}

/// In place of the button that moves them, if another computer keeps the list. It has no
/// name if it started the unit.
pub(super) fn move_there(others: usize, there: usize, keeper: Option<&str>) -> String {
    match (others, there, keeper) {
        (1, 0, Some(name)) => format!("To move it, open this page on {name}."),
        (_, 0, Some(name)) => format!("To move them, open this page on {name}."),
        (1, _, Some(name)) => format!("To move the other one, open this page on {name}."),
        (_, _, Some(name)) => format!("To move the other {others}, open this page on {name}."),
        (1, 0, None) => "To move it, open this page on the computer that keeps your list.".into(),
        (_, 0, None) => "To move them, open this page on the computer that keeps your list.".into(),
        (1, _, None) => {
            "To move the other one, open this page on the computer that keeps your list.".into()
        }
        (_, _, None) => {
            format!(
                "To move the other {others}, open this page on the computer that keeps your list."
            )
        }
    }
}

/// The same in the question whether to use a Wi-Fi.
pub(super) fn wait_there(count: usize, names: &str, keeper: Option<&str>) -> String {
    match (count, keeper) {
        (1, Some(name)) => {
            format!("{names} stays where it is until somebody moves it on {name}.")
        }
        (_, Some(name)) => {
            format!("These stay where they are until somebody moves them on {name}: {names}.")
        }
        (1, None) => format!(
            "{names} stays where it is until somebody moves it on the computer that keeps your \
             list."
        ),
        (_, None) => format!(
            "These stay where they are until somebody moves them on the computer that keeps your \
             list: {names}."
        ),
    }
}

/// Below the networks to choose from, if this computer may not send a password.
pub(super) fn type_there(keeper: Option<&str>) -> String {
    match keeper {
        Some(name) => format!("For a Wi-Fi that is not here, open this page on {name}."),
        None => {
            "For a Wi-Fi that is not here, open this page on the computer that keeps your list."
                .into()
        }
    }
}

/// The title of the last question.
pub(super) fn ask_move(names: &[&str], network: &str) -> String {
    let network = plain(network);
    match names {
        [one] => {
            let one = plain(one);
            format!("Move {one} to \"{network}\"?")
        }
        _ => {
            let count = names.len();
            format!("Move {count} devices to \"{network}\"?")
        }
    }
}

/// The same if nobody moves now.
pub(super) fn ask_use(place: Option<&str>, network: &str) -> String {
    let network = plain(network);
    match place.map(plain) {
        Some(place) => format!("Use \"{network}\" for {place}?"),
        None => format!("Use \"{network}\" for all devices?"),
    }
}

pub(super) const NOBODY_MOVES: &str = "No device has to move now.";

/// The same if the computer that keeps the list has to move some of them.
pub(super) const NOBODY_MOVES_YET: &str = "No device moves now.";

/// The same if some of them would have to.
pub(super) const NOBODY_CAN_MOVE: &str = "No device can move there yet.";

/// Follows the two above if the rule is for all devices.
pub(super) const NEW_ONES: &str = "Each new one gets this Wi-Fi with a single yes.";

/// The same for a group. The card proposes the Wi-Fi for all.
pub(super) const NEW_IN_GROUP: &str = "For a new device, select \"Another Wi-Fi\" on its card, and \
                                       then this group.";

pub(super) fn has_tag(count: usize, place: &str) -> String {
    let place = plain(place);
    match count {
        1 => format!("It is in \"{place}\" now, and this group has a Wi-Fi of its own."),
        _ => format!("They are in \"{place}\" now, and this group has a Wi-Fi of its own."),
    }
}

pub(super) fn gets_password(count: usize) -> &'static str {
    match count {
        1 => "It gets the password of this Wi-Fi and keeps it.",
        _ => {
            "Each one gets the password of this Wi-Fi and keeps it. One goes first. The others \
              follow only when EvolOS reaches it there."
        }
    }
}

/// Firmware 0.9 stays in a Wi-Fi in which nobody reaches it.
pub(super) fn may_need_cable(count: usize) -> &'static str {
    match count {
        1 => "If EvolOS does not reach it there, you have to plug it in over USB once.",
        _ => "If EvolOS does not reach the first one there, you have to plug it in over USB once.",
    }
}

pub(super) fn is_elsewhere(mine: &str, network: &str) -> String {
    let (mine, network) = (plain(mine), plain(network));
    format!(
        "This computer is in \"{mine}\". It has to reach devices in \"{network}\" from there. A \
         guest Wi-Fi often keeps them apart."
    )
}

pub(super) fn are_there_already(count: usize) -> String {
    match count {
        1 => "One device is in it already.".into(),
        _ => format!("{count} devices are in it already."),
    }
}

pub(super) fn are_moving_already(count: usize) -> String {
    match count {
        1 => "One other device is part of the move that goes on.".into(),
        _ => format!("{count} other devices are part of the move that goes on."),
    }
}

pub(super) fn were_there(count: usize) -> String {
    match count {
        1 => "One device was in it before, and EvolOS does not reach it now.".into(),
        _ => format!("{count} devices were in it before, and EvolOS does not reach them now."),
    }
}

pub(super) fn keep_their_own(count: usize) -> String {
    match count {
        1 => "One device keeps the Wi-Fi of its other group.".into(),
        _ => format!("{count} devices keep the Wi-Fi of their other groups."),
    }
}

pub(super) fn ask_remove(place: Option<&str>) -> String {
    match place.map(plain) {
        Some(place) => format!("Remove the Wi-Fi of {place}?"),
        None => "Remove the Wi-Fi of all devices?".into(),
    }
}

/// Which rule counts then for so many devices with these names, or for all of them. No place
/// means the rule for all.
pub(super) fn belong_to(
    names: Option<(usize, &str)>,
    network: &str,
    place: Option<&str>,
) -> String {
    let network = plain(network);
    match (names, place.map(plain)) {
        (None, None) => {
            format!("These devices then belong to \"{network}\", like all others.")
        }
        (None, Some(place)) => {
            format!("These devices then belong to \"{network}\", the Wi-Fi of {place}.")
        }
        (Some((1, name)), None) => {
            format!("{name} then belongs to \"{network}\", the Wi-Fi of all devices.")
        }
        (Some((1, name)), Some(place)) => {
            format!("{name} then belongs to \"{network}\", the Wi-Fi of {place}.")
        }
        (Some((_, names)), None) => {
            format!("These then belong to \"{network}\", the Wi-Fi of all devices: {names}.")
        }
        (Some((_, names)), Some(place)) => {
            format!("These then belong to \"{network}\", the Wi-Fi of {place}: {names}.")
        }
    }
}

/// The same if no other rule counts for them.
pub(super) fn stay(names: Option<(usize, &str)>) -> String {
    match names {
        None => "These devices stay in the Wi-Fi in which they are.".into(),
        Some((1, name)) => format!("{name} stays in the Wi-Fi in which it is."),
        Some((_, names)) => format!("These stay in the Wi-Fi in which they are: {names}."),
    }
}

pub(super) const NOT_BY_THEMSELVES: &str = "None of them moves before you say so.";

/// Follows a sentence which says that nobody moves.
pub(super) fn still_goes(name: &str) -> String {
    let name = plain(name);
    format!("Only {name} still changes its Wi-Fi, because EvolOS told it already.")
}

pub(super) fn is_joining(name: &str) -> String {
    let name = plain(name);
    format!("This computer is joining \"{name}\" right now. Try again in a few seconds.")
}

pub(super) fn only_wpa3(name: &str) -> String {
    let name = plain(name);
    format!("\"{name}\" allows only WPA3, which devices cannot do yet. Choose another Wi-Fi.")
}

pub(super) fn no_password(name: &str) -> String {
    let name = plain(name);
    format!("EvolOS does not know the password of \"{name}\". Type it once.")
}

/// For somebody who wants to tell the devices a new password.
pub(super) fn same_name(name: &str) -> String {
    let name = plain(name);
    format!(
        "Your devices use \"{name}\" already. If only its password is new, plug each device in \
         once, or give the router the old password."
    )
}

/// What the list shows, on the button that ends it.
pub(super) fn in_filter(network: &str, is_there: bool, hides: bool) -> String {
    let network = plain(network);
    match (hides, is_there) {
        (true, _) => "Chosen by Wi-Fi".into(),
        (false, true) => format!("In \"{network}\""),
        (false, false) => format!("Not in \"{network}\""),
    }
}

/// The button for the other devices of the same rule.
pub(super) fn other_filter(others: usize, are_there: bool) -> String {
    match (others, are_there) {
        (1, false) => "Show the one that is not there".into(),
        (_, false) => format!("Show the {others} that are not there"),
        (1, true) => "Show the one that is there".into(),
        (_, true) => format!("Show the {others} that are there"),
    }
}

pub(super) fn which_wifi(place: Option<&str>) -> String {
    match place.map(plain) {
        Some(place) => format!("Which Wi-Fi for {place}?"),
        None => "Which Wi-Fi for all devices?".into(),
    }
}

pub(super) fn password_of(network: &str) -> String {
    let network = plain(network);
    format!("The password of \"{network}\"")
}
