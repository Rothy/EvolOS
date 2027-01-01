//! Finds a model, a Wi-Fi or a device by its name for the AI, and does the same as the
//! buttons.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{DeviceIds, ModelOffer, ModelState, RemoteModel};

use crate::{
    Action, Setup,
    drivers::{plain, title},
    library::is_unusable,
    models::{Standing, described},
};

/// Stays the same model, also if the list changes while a person thinks about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelAt {
    /// The id in the list of those that can run on this PC.
    ThisPc(String),
    Elsewhere(RemoteModel),
}

/// What somebody wants with a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelWish {
    Use,
    Remove,
}

/// What somebody wants with a driver of their own or from the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverWish {
    Build,
    /// Loads it, or looks for one first.
    Load,
    Start,
    Remove,
}

/// "Qwen 3 8b" means "Qwen3-8B".
fn compact(name: &str) -> String {
    let letters = name.chars().filter(|letter| letter.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

enum Missed {
    Nothing,
    /// How a person sees them.
    Several(Vec<String>),
}

/// Something that can be found, its name, and how a person sees it.
struct Known<T> {
    it: T,
    name: String,
    shown: String,
}

/// The one with this name, or else the only one whose name has it inside.
fn the_one<T>(all: impl Iterator<Item = Known<T>>, wanted: &str) -> Result<(T, String), Missed> {
    let (raw, wanted) = (wanted.trim(), compact(wanted));
    let is_same = |one: &Known<T>| one.name == raw && !raw.is_empty();
    let is_like = |one: &Known<T>| !wanted.is_empty() && compact(&one.name) == wanted;
    let has = |one: &Known<T>| !wanted.is_empty() && compact(&one.name).contains(&wanted);
    let mut all: Vec<Known<T>> = all.filter(|one| is_same(one) || has(one)).collect();
    if all.iter().any(is_same) {
        all.retain(is_same);
    } else if all.iter().any(is_like) {
        all.retain(is_like);
    }
    match all.len() {
        0 => Err(Missed::Nothing),
        1 => {
            let one = all.remove(0);
            Ok((one.it, one.shown))
        }
        _ => Err(Missed::Several(
            all.into_iter().map(|one| one.shown).collect(),
        )),
    }
}

impl Setup {
    /// The model that somebody means and how a person sees it, or why there is none.
    pub fn model_called(&self, name: &str) -> Result<(ModelAt, String), String> {
        let here = self.library.offers().iter().map(|offer| Known {
            it: ModelAt::ThisPc(offer.id.clone()),
            name: offer.name.clone(),
            shown: offer.name.clone(),
        });
        let (chosen, others) = (self.models.chosen(), self.models.others());
        let chosen = chosen.into_iter().map(|(_, model, _)| model);
        let others = others.into_iter().chain(self.models.in_the_cloud());
        let elsewhere = chosen.chain(others.map(|(_, model)| model));
        let elsewhere = elsewhere.map(|model| Known {
            it: ModelAt::Elsewhere(model.clone()),
            name: model.name.clone(),
            shown: described(model),
        });
        the_one(here.chain(elsewhere), name).map_err(|missed| match missed {
            Missed::Nothing => "EvolOS knows no model with this name.".into(),
            Missed::Several(names) => {
                format!("Several models have this name: {}.", names.join(", "))
            }
        })
    }

    /// The button that does it, or why there is none now.
    fn model_button(&self, at: &ModelAt, wish: ModelWish) -> Result<Action, String> {
        match at {
            ModelAt::ThisPc(id) => {
                let mut offers = self.library.offers().iter().enumerate();
                let (place, offer) = offers
                    .find(|(_, offer)| offer.id == *id)
                    .ok_or("This model is not in the list any more.")?;
                match wish {
                    ModelWish::Use => self.button_to_use(place, offer),
                    ModelWish::Remove => button_to_remove(place, offer),
                }
            }
            ModelAt::Elsewhere(model) => {
                let chosen = self.models.chosen();
                let chosen = chosen.into_iter().find(|(_, one, _)| *one == model);
                let others = self.models.others().into_iter();
                let mut others = others.chain(self.models.in_the_cloud());
                match (wish, chosen) {
                    (ModelWish::Use, Some((.., Standing::Answers))) => {
                        Err("This model answers already.".into())
                    }
                    (ModelWish::Use, Some((index, ..))) => Ok(Action::UseModel(index)),
                    (ModelWish::Remove, Some((index, ..))) => Ok(Action::RemoveModel(index)),
                    (ModelWish::Use, None) => others
                        .find(|(_, one)| *one == model)
                        .map(|(index, _)| Action::UseModel(index))
                        .ok_or_else(|| "This model is not in the list any more.".into()),
                    (ModelWish::Remove, None) => Err("This model is not in use.".into()),
                }
            }
        }
    }

    fn button_to_use(&self, place: usize, offer: &ModelOffer) -> Result<Action, String> {
        use ModelState::{
            Checking, Failed, Loading, Next, Offered, OnStick, Outdated, Running, Waiting,
        };
        match offer.state {
            Running if self.models.has_chosen() => Ok(Action::UseThisPc),
            Running | Next => Err("This model answers already.".into()),
            Loading { .. } | Waiting { .. } | Checking => Err("This model is loading.".into()),
            state if is_unusable(state) => {
                Err("This model did not start here. Setup says why.".into())
            }
            OnStick | Outdated { .. } if self.has_memory(offer) => Ok(Action::Next(place)),
            OnStick | Outdated { .. } | Offered | Failed(_) => match self.why_not(offer) {
                Some(why) => Err(why),
                None => Ok(Action::Load(place)),
            },
        }
    }

    /// What will happen, or why nothing can. Without an effect.
    pub fn can_change_model(&self, at: &ModelAt, wish: ModelWish) -> Result<(), String> {
        self.model_button(at, wish).map(|_| ())
    }

    /// Presses the button. Whether Setup asks the person about it now, such as before a
    /// download or before a chat goes to another computer.
    pub fn change_model(&mut self, at: &ModelAt, wish: ModelWish) -> Result<bool, String> {
        let button = self.model_button(at, wish)?;
        self.act(button);
        Ok(self.question.is_some())
    }

    /// Whether Setup will ask the person before this model answers.
    pub fn asks_before_using(&self, at: &ModelAt) -> bool {
        match self.model_button(at, ModelWish::Use) {
            Ok(Action::Load(_)) => true,
            Ok(Action::UseModel(index)) => self.models.needs_consent(index),
            _ => false,
        }
    }
}

/// The Wi-Fi.
impl Setup {
    /// The exact name of the network that somebody means, and how a person sees it.
    pub fn wifi_called(&mut self, name: &str) -> Result<(String, String), String> {
        if !self.wifi.has_card() {
            return Err("This PC has no Wi-Fi card that EvolOS can use.".into());
        }
        let all = self.wifi.shown().map(|network| Known {
            it: network.name.clone(),
            name: network.name.clone(),
            shown: plain(&network.name),
        });
        let found = the_one(all, name);
        let (network, shown) = match found {
            Ok(found) => found,
            Err(Missed::Nothing) => {
                self.look_for_wifi();
                let text = "EvolOS sees no Wi-Fi with this name. It looks again now.";
                return Err(text.into());
            }
            Err(Missed::Several(_)) => {
                let text = "Several networks have this name. Choose one in Setup, under Network.";
                return Err(text.into());
            }
        };
        if self.wifi.is_joined(&network) {
            return Err(format!("This PC is connected to {shown} already."));
        }
        Ok((network, shown))
    }

    /// Chooses the network, in the open section. Its password or a yes may still be missing.
    pub fn choose_wifi_called(&mut self, name: &str) -> Result<(), String> {
        let place = self.wifi.place(name);
        let place = place.ok_or("This Wi-Fi is out of reach now.")?;
        // A second click would close it.
        if !self.wifi.is_chosen(name) {
            self.act(Action::ChooseWifi(place));
        }
        Ok(())
    }
}

/// The drivers that a person keeps or needs.
impl Setup {
    /// The device that somebody means, and how a person sees it. Devices of the same kind
    /// have the same driver.
    pub fn device_called(&self, name: &str) -> Result<(DeviceIds, String), String> {
        let unused = self.all_unused().iter();
        let unused = unused.map(|device| (device.ids(), device.name.as_str()));
        let mut all: Vec<Known<DeviceIds>> = Vec::new();
        for (ids, name) in unused.chain(self.kept_devices()) {
            if all.iter().all(|one| one.it != ids) {
                let (title, _) = title(name, ids);
                all.push(Known {
                    it: ids,
                    name: title.clone(),
                    shown: title,
                });
            }
        }
        the_one(all.into_iter(), name).map_err(|missed| match missed {
            Missed::Nothing => "Setup shows no device with this name that needs a driver.".into(),
            Missed::Several(names) => {
                format!("Several devices have this name: {}.", names.join(", "))
            }
        })
    }

    /// The button that does it, or why there is none now.
    pub fn driver_button(&self, ids: DeviceIds, wish: DriverWish) -> Result<Action, String> {
        let mut devices = self.all_unused().iter();
        let index = devices.position(|device| device.ids() == ids);
        let index = index.ok_or("This device is not connected.");
        match wish {
            DriverWish::Build => Ok(Action::Build(index?)),
            DriverWish::Start => {
                let all = self.all_unused().iter().enumerate();
                let mut same = all.filter(|(_, device)| device.ids() == ids);
                index?;
                let index = same.find(|(index, _)| self.can_start_driver(*index));
                let index = index.ok_or("Its driver does not have to start again.")?;
                Ok(Action::StartAgain(index.0))
            }
            DriverWish::Load => self.button_to_load(index?, ids),
            DriverWish::Remove if self.keeps_driver(ids) => Ok(Action::RemoveDriver(ids)),
            DriverWish::Remove => Err("You keep no driver for this device.".into()),
        }
    }
}

fn button_to_remove(place: usize, offer: &ModelOffer) -> Result<Action, String> {
    use ModelState::{OnStick, Outdated, Running};
    let is_here = matches!(offer.state, OnStick | Outdated { .. }) || is_unusable(offer.state);
    match offer.state {
        _ if offer.is_included => Err("This model belongs to EvolOS and stays.".into()),
        Running => Err("This model answers now. Choose another one first.".into()),
        _ if is_here => Ok(Action::Remove(place)),
        _ => Err("This model is not on this PC.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Effect,
        state::{
            Question,
            tests::{Screen, allow, using, with_models},
        },
    };
    use alloc::vec;
    use evolos_protocol::{LibraryEvent, LibraryRequest};

    fn with(id: &str, state: ModelState) -> Setup {
        let mut setup = Screen::full().setup;
        let id = id.into();
        setup.library(LibraryEvent::State { id, state });
        setup.take_effects();
        setup
    }

    #[test]
    fn a_model_is_found_by_its_name_only_if_it_is_clear() {
        let setup = with_models().setup;
        let (gemma, shown) = setup.model_called("Gemma 3 4B").unwrap();
        assert!(matches!(&gemma, ModelAt::Elsewhere(model) if model.name == "gemma3:4b"));
        assert!(shown.starts_with("gemma3:4b on "), "{shown}");
        for name in ["", "?", "llama"] {
            assert!(setup.model_called(name).unwrap_err().contains("no model"));
        }
        let several = setup.model_called("3").unwrap_err();
        assert!(several.contains("gemma3:4b") && several.contains("qwen3:30b"));
    }

    #[test]
    fn a_chat_goes_to_another_computer_only_after_a_yes() {
        let mut setup = with_models().setup;
        setup.take_effects();
        let (gemma, _) = setup.model_called("gemma3:4b").unwrap();
        assert!(setup.can_change_model(&gemma, ModelWish::Remove).is_err());
        assert!(setup.asks_before_using(&gemma));
        assert_eq!(setup.change_model(&gemma, ModelWish::Use), Ok(true));
        assert_eq!(setup.question, Some(Question::UseModel(0)));
        assert_eq!(setup.take_effects(), []);
        setup.act(Action::Agree);
        let sent = setup.take_effects();
        assert!(sent.contains(&allow()) && sent.contains(&using(&["gemma3:4b"])));
        assert!(!setup.asks_before_using(&gemma), "once for each server");
        assert_eq!(setup.change_model(&gemma, ModelWish::Remove), Ok(false));
        assert!(setup.take_effects().contains(&using(&[])));
    }

    #[test]
    fn a_model_of_this_pc_does_what_its_button_does() {
        let names = |setup: &Setup| -> Vec<(String, String, bool)> {
            let offers = setup.library.offers().iter();
            let all = offers.map(|one| (one.id.clone(), one.name.clone(), one.is_included));
            all.collect()
        };
        let setup = Screen::full().setup;
        let (id, name, _) = names(&setup).into_iter().find(|one| !one.2).unwrap();
        let ask = |request| vec![Effect::Library(request)];

        let mut setup = with(&id, ModelState::Offered);
        let (model, shown) = setup.model_called(&name).unwrap();
        assert_eq!((&model, &shown), (&ModelAt::ThisPc(id.clone()), &name));
        assert!(setup.can_change_model(&model, ModelWish::Remove).is_err());
        assert_eq!(setup.change_model(&model, ModelWish::Use), Ok(true));
        assert_eq!(setup.question, Some(Question::Load(id.clone())));
        assert_eq!(setup.take_effects(), [], "a person agrees to the download");

        let mut setup = with(&id, ModelState::OnStick);
        assert_eq!(setup.change_model(&model, ModelWish::Use), Ok(false));
        let used = LibraryRequest::Use { id: id.clone() };
        assert_eq!(setup.take_effects(), ask(used));
        assert_eq!(setup.change_model(&model, ModelWish::Remove), Ok(false));
        let removed = LibraryRequest::Remove { id: id.clone() };
        assert_eq!(setup.take_effects(), ask(removed));

        for state in [ModelState::Checking, ModelState::Running] {
            let setup = with(&id, state);
            for wish in [ModelWish::Use, ModelWish::Remove] {
                let why = setup.can_change_model(&model, wish);
                assert!(why.is_err(), "{state:?} {wish:?}");
            }
        }
        let (usual, ..) = names(&setup).into_iter().find(|one| one.2).unwrap();
        let setup = with(&usual, ModelState::OnStick);
        let why = setup.can_change_model(&ModelAt::ThisPc(usual), ModelWish::Remove);
        assert!(why.unwrap_err().contains("stays"));
    }
}
