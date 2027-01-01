//! What the AI names, such as a song, a model or a device: finds the one it means, shows its
//! full name on the card and does the same as the buttons of the views.

use alloc::{format, string::String, vec::Vec};
use evolos_actions::{Call, Missed, PickId, may_be_later, the_one};
use evolos_device::PublicKey;
use evolos_devices_view::{Called, DeviceWish};
use evolos_player_view::Wish;
use evolos_protocol::{DeviceIds, Updates};
use evolos_setup::{Action as Change, DriverWish, ModelAt, ModelWish, Section};

use crate::{
    app::{Action, App},
    view::cells::{can_restart, is_for_view},
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum At {
    /// The number of the file, which is never used again for another one.
    Song(u32),
    /// In the open song, in milliseconds.
    Time(u64),
    Model(ModelAt),
    /// The exact name.
    Wifi(String),
    /// It needs a driver.
    Device(DeviceIds),
    /// It is paired, or another computer of the unit.
    Owned(Called),
    /// A sensor or switch of a paired device, and its exact name.
    Connection(PublicKey, String),
    /// The exact name.
    Cell(String),
}

/// What a card or the next step is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    /// As the view shows it, not as somebody wrote it.
    pub name: String,
    at: At,
}

/// What a model hears of it later. It can be on another computer, so it gets no name that it
/// did not say itself: not the full title, not the address of a server.
pub(crate) const fn heard(is_done: bool) -> &'static str {
    match is_done {
        true => "Done. If something is left to do, I asked you on the screen.",
        false => "I ask you first, or there is something left to do for you.",
    }
}

/// Letters of a name that fit on the card. A file can have a much longer one.
const MOST: usize = 100;

fn short(name: String) -> String {
    match name.char_indices().nth(MOST) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name,
    }
}

const fn model_wish(id: PickId) -> Option<ModelWish> {
    match id {
        PickId::UseModel => Some(ModelWish::Use),
        PickId::RemoveModel => Some(ModelWish::Remove),
        _ => None,
    }
}

const fn driver_wish(id: PickId) -> Option<DriverWish> {
    match id {
        PickId::BuildDriver => Some(DriverWish::Build),
        PickId::LoadDriver => Some(DriverWish::Load),
        PickId::StartDriver => Some(DriverWish::Start),
        PickId::RemoveDriver => Some(DriverWish::Remove),
        _ => None,
    }
}

const fn device_wish(id: PickId) -> Option<DeviceWish> {
    match id {
        PickId::OpenDevice => Some(DeviceWish::Open),
        PickId::UpdateDevice => Some(DeviceWish::Update),
        PickId::RemoveDevice => Some(DeviceWish::Remove),
        PickId::MoveAutomation => Some(DeviceWish::RunAutomation),
        PickId::RenameDevice => Some(DeviceWish::Rename),
        PickId::TagDevice => Some(DeviceWish::Tags),
        PickId::AddConnection => Some(DeviceWish::Connection),
        PickId::UseOutput => Some(DeviceWish::Output),
        PickId::MoveDevice => Some(DeviceWish::Wifi),
        PickId::UpdatesAlone => Some(DeviceWish::Updates(Updates::Automatic)),
        PickId::UpdatesAsked => Some(DeviceWish::Updates(Updates::Manual)),
        PickId::UpdatesNever => Some(DeviceWish::Updates(Updates::Never)),
        PickId::EndUse => Some(DeviceWish::EndUse),
        PickId::RepairUse => Some(DeviceWish::RepairUse),
        _ => None,
    }
}

/// The question on the card, and its button.
pub(crate) const fn card_of(id: PickId) -> (&'static str, &'static str) {
    match id {
        PickId::PlaySong => ("Play this music?", "Play"),
        PickId::JumpTo => ("Jump to this time in the music?", "Jump"),
        PickId::UseModel => ("Use this model?", "Use it"),
        PickId::RemoveModel => ("Remove this model?", "Remove"),
        PickId::JoinWifi => ("Connect to this Wi-Fi?", "Connect"),
        PickId::BuildDriver => ("Build a driver for this device?", "Build"),
        PickId::LoadDriver => ("Look for a driver for this device?", "Look"),
        PickId::StartDriver => ("Start the driver of this device again?", "Start"),
        PickId::RemoveDriver => ("Remove the driver of this device?", "Remove"),
        PickId::OpenDevice => ("Open this device?", "Open"),
        PickId::UpdateDevice => ("Install the new firmware on this device?", "Install"),
        PickId::RemoveDevice => ("Remove this device?", "Remove"),
        PickId::MoveAutomation => ("Run Automation on this computer?", "Run it there"),
        PickId::RenameDevice => ("Change the name of this device?", "Change it"),
        PickId::TagDevice => ("Change the tags of this device?", "Change them"),
        PickId::AddConnection => ("Add a connection to this device?", "Add it"),
        PickId::ChangeConnection => ("Change this connection?", "Change it"),
        PickId::UseOutput => ("Let this device use another one?", "Choose"),
        PickId::MoveDevice => ("Change the Wi-Fi of this device?", "Change it"),
        PickId::UpdatesAlone => ("Let this device get new firmware by itself?", "Let it"),
        PickId::UpdatesAsked => ("Ask you before this device gets new firmware?", "Ask me"),
        PickId::UpdatesNever => ("Give this device no new firmware any more?", "Never"),
        PickId::EndUse => ("End that these devices work together?", "End it"),
        PickId::RepairUse => ("Let these devices work together again?", "Set it up"),
        PickId::RestartCell => ("Start this part of EvolOS again?", "Restart"),
    }
}

/// Whether the text may be about later. A song with the name "Morning" is not. Only whole
/// words count as the name: "M" is no part of "tomorrow".
pub(crate) fn is_later_without(name: &str, text: &str) -> bool {
    fn plain(word: &str) -> String {
        let word = word.trim_matches(|letter: char| !letter.is_alphanumeric());
        word.to_lowercase()
    }
    let name: Vec<String> = name.split_whitespace().map(plain).collect();
    let text: Vec<&str> = text.split_whitespace().collect();
    let mut rest = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let next = text[at..].iter().take(name.len());
        if !name.is_empty() && next.map(|word| plain(word)).eq(name.iter().cloned()) {
            // What was before it and what comes after it stay apart.
            rest.push(",");
            at += name.len();
        } else {
            rest.push(text[at]);
            at += 1;
        }
    }
    may_be_later(&rest.join(" "))
}

impl App {
    /// Finds what a model named, or says why it cannot be done. Nothing happens yet.
    pub(crate) fn with_name(&mut self, call: Call, name: Option<&str>) -> Result<Call, String> {
        let Call::Choose(id) = call else {
            return Ok(call);
        };
        let name = name.unwrap_or_default();
        self.named = None;
        let named = match id {
            PickId::PlaySong => self.song_called(name)?,
            PickId::JumpTo => {
                let to = self.player.time_called(name)?;
                let seconds = to / 1000;
                let name = format!("{}:{:02}", seconds / 60, seconds % 60);
                let at = At::Time(to);
                Named { name, at }
            }
            PickId::JoinWifi => {
                let (wifi, name) = self.setup.wifi_called(name)?;
                let at = At::Wifi(wifi);
                Named { name, at }
            }
            PickId::ChangeConnection => {
                let (device, it, name) = self.devices.connection_called(name)?;
                let at = At::Connection(device, it);
                Named { name, at }
            }
            PickId::RestartCell => {
                let name = self.cell_called(name)?;
                let at = At::Cell(name.clone());
                Named { name, at }
            }
            _ if let Some(wish) = model_wish(id) => {
                let (at, name) = self.setup.model_called(name)?;
                self.setup.can_change_model(&at, wish)?;
                let at = At::Model(at);
                Named { name, at }
            }
            _ if let Some(wish) = device_wish(id) => {
                let (it, name) = self.devices.called_for(name, wish)?;
                // Tried with a real model: it took the heater of the balcony for the balcony.
                if let (DeviceWish::Remove, Called::Device(device)) = (wish, it)
                    && let Some((part, name)) = self.devices.part_in(device, &self.asked)
                {
                    let at = At::Connection(device, part);
                    self.named = Some(Named {
                        name: short(name),
                        at,
                    });
                    return Ok(Call::Choose(PickId::ChangeConnection));
                }
                self.devices.steps_to(it, wish)?;
                let at = At::Owned(it);
                Named { name, at }
            }
            _ => {
                let wish = driver_wish(id).ok_or("This cannot be done.")?;
                let (ids, name) = self.setup.device_called(name)?;
                self.setup.driver_button(ids, wish)?;
                let at = At::Device(ids);
                Named { name, at }
            }
        };
        let name = short(named.name);
        self.named = Some(Named { name, ..named });
        Ok(call)
    }

    /// The cell with this name, if the list of cells has the button to start it again.
    fn cell_called(&self, name: &str) -> Result<String, String> {
        let all = self.cells.iter().map(|cell| evolos_actions::Named {
            it: cell,
            name: cell.name.clone(),
            shown: cell.name.clone(),
        });
        let (cell, name) = the_one(all, name).map_err(|missed| match missed {
            Missed::Nothing => "EvolOS has no cell with this name.".into(),
            Missed::Several(names) => {
                format!("Several cells have this name: {}.", names.join(", "))
            }
        })?;
        match can_restart(cell) && !is_for_view(cell) {
            true => Ok(name),
            false => Err("This cell starts by itself when something needs it.".into()),
        }
    }

    fn song_called(&mut self, name: &str) -> Result<Named, String> {
        if !self.has_part_for(Action::OpenMusic) {
            return Err(
                "Music is not on this PC yet. Write \u{201c}play music\u{201d} to add it.".into(),
            );
        }
        if !self.player.knows_files() {
            self.player.begin();
            return Err("EvolOS looks for your music now. Ask again in a moment.".into());
        }
        let found = self.player.called(name);
        let (number, name) = found.ok_or("There is no music with this name.")?;
        let at = At::Song(number);
        Ok(Named { name, at })
    }

    /// What the chat says about it, as a question if it still needs a yes.
    pub(crate) fn told_of(&self, id: PickId, is_done: bool) -> String {
        let Some(Named { name, at }) = &self.named else {
            return card_of(id).0.into();
        };
        let asks = matches!(at, At::Model(at) if self.setup.asks_before_using(at));
        match (id, is_done) {
            (PickId::PlaySong, true) => format!("Playing {name}."),
            (PickId::PlaySong, false) => format!("Play {name}?"),
            (PickId::JumpTo, true) => format!("The music goes on at {name}."),
            (PickId::JumpTo, false) => format!("Jump to {name} in the music?"),
            (PickId::UseModel, true) if asks => format!("{name} needs your yes first."),
            (PickId::UseModel, true) => format!("{name} answers next."),
            (PickId::UseModel, false) => format!("Use {name}?"),
            (PickId::RemoveModel, true) => format!("{name} is removed."),
            (PickId::RemoveModel, false) => format!("Remove {name}?"),
            (PickId::JoinWifi, true) => format!("Connecting to {name}."),
            (PickId::JoinWifi, false) => format!("Connect to {name}?"),
            (PickId::BuildDriver, _) => format!("Here you build a driver for {name}."),
            (PickId::LoadDriver, _) if self.has_driver_for(at) => {
                format!("There is a driver for {name}. Setup asks you before it is loaded.")
            }
            (PickId::LoadDriver, _) => format!("Looking for a driver for {name}."),
            (PickId::StartDriver, true) => format!("The driver for {name} starts again."),
            (PickId::StartDriver, false) => format!("Start the driver for {name} again?"),
            (PickId::RemoveDriver, _) => {
                format!("Setup asks you before it removes the driver for {name}.")
            }
            (PickId::OpenDevice, _) => format!("Here is {name}."),
            (PickId::UpdateDevice, true) => format!("{name} gets the new firmware."),
            (PickId::UpdateDevice, false) => format!("Install the new firmware on {name}?"),
            (PickId::RemoveDevice, _) => format!("EvolOS asks you before it removes {name}."),
            (PickId::MoveAutomation, _) => {
                format!("EvolOS asks you before Automation moves to {name}.")
            }
            (PickId::UpdatesAlone, true) => format!("{name} gets new firmware by itself now."),
            (PickId::UpdatesAlone, false) => format!("Let {name} get new firmware by itself?"),
            (PickId::UpdatesAsked, true) => {
                format!("{name} gets new firmware only when you say so.")
            }
            (PickId::UpdatesAsked, false) => {
                format!("Give {name} new firmware only when you say so?")
            }
            (PickId::UpdatesNever, true) => format!("{name} gets no new firmware any more."),
            (PickId::UpdatesNever, false) => format!("Give {name} no new firmware any more?"),
            (PickId::EndUse, _) => format!("EvolOS asks you before it ends this for {name}."),
            (PickId::RepairUse, _) => format!("EvolOS asks you before it sets up {name} again."),
            (PickId::RestartCell, true) => format!("{name} starts again."),
            (PickId::RestartCell, false) => format!("Start {name} again?"),
            (PickId::RenameDevice, _) => format!("Here you change the name of {name}."),
            (PickId::TagDevice, _) => format!("Here you change the tags of {name}."),
            (PickId::AddConnection, _) => format!("Here you add a connection to {name}."),
            (PickId::ChangeConnection, _) => format!("Here you change or remove {name}."),
            (PickId::UseOutput, _) => format!("Here you choose what {name} uses."),
            (PickId::MoveDevice, _) => format!("Here you change the Wi-Fi of {name}."),
        }
    }

    /// Whether the list has one, so that Setup asks at once.
    fn has_driver_for(&self, at: &At) -> bool {
        let At::Device(ids) = *at else {
            return false;
        };
        let button = self.setup.driver_button(ids, DriverWish::Load);
        matches!(button, Ok(Change::LoadDriver(_)))
    }

    /// Does it with what [`App::with_name`] found.
    pub(crate) fn choose(&mut self, id: PickId) {
        let Some(Named { at, .. }) = self.named.take() else {
            return;
        };
        let done = match at {
            At::Song(number) => match self.player.play(number) {
                true => Ok(()),
                false => Err("This music is gone.".into()),
            },
            At::Time(to) => {
                self.follow_music(&Wish::Jump(to));
                Ok(())
            }
            At::Model(at) => {
                // Its own question is there, and what comes of it.
                self.open(Section::Model);
                let wish = model_wish(id).unwrap_or(ModelWish::Use);
                self.setup.change_model(&at, wish).map(|_| ())
            }
            At::Wifi(name) => {
                self.open(Section::Network);
                self.setup.choose_wifi_called(&name)
            }
            At::Device(ids) => {
                self.open(Section::Hardware);
                let button = driver_wish(id).map(|wish| self.setup.driver_button(ids, wish));
                match button {
                    Some(Ok(button)) => {
                        self.change(button);
                        Ok(())
                    }
                    Some(Err(problem)) => Err(problem),
                    None => Ok(()),
                }
            }
            At::Cell(name) => {
                let place = self.cells.iter().position(|cell| cell.name == name);
                match place {
                    Some(place) => {
                        self.act(Action::EndCell(place));
                        Ok(())
                    }
                    None => Err("This cell is gone.".into()),
                }
            }
            At::Connection(device, name) => {
                self.show_devices("");
                let steps = self.devices.steps_to_connection(device, &name);
                steps.map(|steps| self.press_on_devices(steps))
            }
            At::Owned(it) => {
                let wish = device_wish(id).unwrap_or(DeviceWish::Open);
                self.show_devices("");
                let steps = self.devices.steps_to(it, wish);
                steps.map(|steps| self.press_on_devices(steps))
            }
        };
        if let Err(problem) = done {
            self.hint = Some((problem, true));
        }
    }
}

#[cfg(test)]
mod tests;
