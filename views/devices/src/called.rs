//! Finds a device or another computer by its name for the AI, and the buttons that do what
//! somebody wants with it.

use alloc::{format, string::String, vec, vec::Vec};
use evolos_actions::{Missed, Named, is_written_in, the_one};
use evolos_device::{PublicKey, Right};
use evolos_protocol::{DeviceKind, Updates};

use crate::{
    Action, Devices, apart::NOT_THERE, firmware::offer, jobs::NO_CHANGE, state::Known,
    unit::manager_name, words::plain,
};

const GONE: &str = "This device is gone.";
const NOT_CONNECTED: &str = "This device is not connected.";
const NOT_EMBEDDED: &str = "This works only for a device with EvolOS Embedded.";
const NO_SETUP: &str =
    "For this, turn on \u{201c}Change the setup\u{201d} on the page of the device.";

/// What somebody means with a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Called {
    Device(PublicKey),
    /// Another EvolOS of the unit.
    Computer(PublicKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceWish {
    Open,
    /// Installs the firmware that is ready for it.
    Update,
    Remove,
    /// Automation should run there.
    RunAutomation,
    Rename,
    Tags,
    /// One more sensor or switch at its pins.
    Connection,
    /// It should use an output of another device.
    Output,
    Wifi,
    /// What happens with new firmware from now on.
    Updates(Updates),
    EndUse,
    RepairUse,
}

/// The one that the text means: by its own name, or together with that of its device, such as
/// "the light in the kitchen".
pub(crate) fn the_connection<'a>(all: &[Known<'a>], text: &str) -> Result<Known<'a>, Missed> {
    let has = |name: &str| is_written_in(name, text);
    let mut both: Vec<_> = all.iter().filter(|one| has(one.name)).collect();
    both.retain(|one| one.is_at(text));
    if both.iter().any(|one| has(one.device_name)) {
        both.retain(|one| has(one.device_name));
    }
    // "Garden light" does not mean "light".
    let longest = both.iter().map(|one| one.name.len()).max();
    both.retain(|one| Some(one.name.len()) == longest);
    if let [one] = both[..] {
        return Ok(*one);
    }
    let named = |with_device: bool| {
        let all = all.iter().map(move |one| {
            let (device, name) = (one.device_name, one.name);
            Named {
                it: *one,
                name: match with_device {
                    true => format!("{device} {name}"),
                    false => name.into(),
                },
                shown: shown(one),
            }
        });
        the_one(all, text)
    };
    let (one, _) = named(false).or_else(|missed| match missed {
        Missed::Nothing => named(true),
        several => Err(several),
    })?;
    Ok(one)
}

fn shown(one: &Known) -> String {
    format!("{}: {}", plain(one.device_name), plain(one.name))
}

impl Devices {
    /// The sensor or switch that this name means: its device, its exact name, and how a person
    /// sees it.
    pub fn connection_called(&self, name: &str) -> Result<(PublicKey, String, String), String> {
        let all: Vec<Known> = self.functions().collect();
        let one = the_connection(&all, name).map_err(|missed| match missed {
            Missed::Nothing => "Your devices have no sensor and no switch with this name.".into(),
            Missed::Several(names) => format!("Several have this name: {}.", names.join(", ")),
        })?;
        Ok((one.device, one.name.into(), shown(&one)))
    }

    /// The sensor or switch of this device that the text names, as in "remove the heater from
    /// the balcony". The name of the device itself can have such a word, too.
    pub fn part_in(&self, device: PublicKey, text: &str) -> Option<(String, String)> {
        let all = self.device(device)?.known();
        let named = all.filter(|one| {
            is_written_in(one.name, text) && !is_written_in(one.name, one.device_name)
        });
        let one = named.max_by_key(|one| one.name.len())?;
        Some((one.name.into(), shown(&one)))
    }

    /// The buttons that open it.
    pub fn steps_to_connection(
        &self,
        device: PublicKey,
        name: &str,
    ) -> Result<Vec<Action>, String> {
        let mut functions = self.device(device).ok_or(GONE)?.functions.iter();
        let place = functions.position(|one| one.function.name == name);
        let place = place.ok_or("This connection is gone.")?;
        if !self.may(Action::Details(place)) {
            return Err(NO_CHANGE.into());
        }
        Ok(vec![Action::Open(device), Action::Details(place)])
    }

    /// What this name means, and how a person sees it.
    pub fn called(&self, name: &str) -> Result<(Called, String), String> {
        let second: Vec<_> = self.with_second_name(name).collect();
        if let [info] = second[..]
            && !self.shows_name(name)
        {
            return Ok((Called::Device(info.key), plain(&info.name)));
        }
        if second.len() > 1 && !self.shows_name(name) {
            let names: Vec<String> = second.iter().map(|info| plain(&info.name)).collect();
            return Err(format!("Several have this name: {}.", names.join(", ")));
        }
        let devices = self.all.iter().map(|device| &device.info);
        let devices = devices.map(|info| (Called::Device(info.key), info.name.clone()));
        let others = self.unit().into_iter().flat_map(|unit| &unit.managers);
        let others = others.filter(|one| !one.is_me);
        let others = others.map(|one| (Called::Computer(one.key), manager_name(one)));
        let all = devices.chain(others).map(|(it, name)| Named {
            it,
            shown: plain(&name),
            name,
        });
        the_one(all, name).map_err(|missed| match missed {
            Missed::Nothing => "Your list has no device and no computer with this name.".into(),
            Missed::Several(names) => format!("Several have this name: {}.", names.join(", ")),
        })
    }

    /// The same, and for a wish that only changes a device also "the button in the hall", if
    /// the device is called "Hall".
    pub fn called_for(&self, name: &str, wish: DeviceWish) -> Result<(Called, String), String> {
        let found = self.called(name);
        let sets_up = matches!(
            wish,
            DeviceWish::Connection
                | DeviceWish::Output
                | DeviceWish::EndUse
                | DeviceWish::RepairUse
        );
        let inside = self.named_in(name).filter(|_| sets_up && found.is_err());
        match inside.and_then(|key| self.device(key)) {
            Some(device) => {
                let it = Called::Device(device.info.key);
                Ok((it, plain(&device.info.name)))
            }
            None => found,
        }
    }

    /// The buttons that lead there one after the other, or why it cannot be done now. What
    /// needs a yes, the last one asks for.
    pub fn steps_to(&self, it: Called, wish: DeviceWish) -> Result<Vec<Action>, String> {
        let last = match (it, wish) {
            (Called::Device(key), DeviceWish::Open) => return Ok(vec![Action::Open(key)]),
            (Called::Computer(key), DeviceWish::Open) => {
                return Ok(vec![Action::AskUnit, Action::AskManager(key)]);
            }
            (Called::Device(key), DeviceWish::Update) => {
                self.can_update(key)?;
                Action::Install
            }
            (Called::Computer(_), DeviceWish::Update) => {
                return Err("The page of this computer has the button to update it.".into());
            }
            (Called::Device(_), DeviceWish::Remove) => Action::Remove,
            (Called::Computer(key), DeviceWish::Remove) => {
                if !self.can_remove(key) {
                    return Err("This computer cannot be removed from the unit here.".into());
                }
                Action::AskRemoveManager(key)
            }
            (Called::Device(_), DeviceWish::RunAutomation) => {
                return Err("Automation needs a computer with EvolOS.".into());
            }
            (Called::Computer(key), DeviceWish::RunAutomation) => {
                self.can_move_to(key)?;
                Action::AskRunThere(key)
            }
            (Called::Computer(_), _) => {
                return Err("This works only for a device, not for another computer.".into());
            }
            (Called::Device(_), DeviceWish::Rename) => Action::AskName,
            (Called::Device(_), DeviceWish::Tags) => Action::EditTags,
            (Called::Device(key), DeviceWish::Connection) => {
                self.can_set_up(key)?;
                Action::AddFunction
            }
            (Called::Device(key), DeviceWish::Output) => {
                self.can_set_up(key)?;
                self.can_use_another(key)?;
                Action::AskUse
            }
            (Called::Device(key), DeviceWish::Wifi) => {
                self.can_set_up(key)?;
                Action::AskNetwork
            }
            (Called::Device(key), DeviceWish::Updates(updates)) => {
                let info = &self.device(key).ok_or(GONE)?.info;
                if info.kind != DeviceKind::Embedded {
                    return Err(NOT_EMBEDDED.into());
                }
                if updates != Updates::Never && !info.rights.has(Right::Develop) {
                    return Err(NO_SETUP.into());
                }
                Action::Updates(updates)
            }
            (Called::Device(key), DeviceWish::EndUse) => Action::EndUse(self.only_use(key, false)?),
            (Called::Device(key), DeviceWish::RepairUse) => {
                Action::RepairUse(self.only_use(key, true)?)
            }
        };
        if !self.may(last) {
            return Err(NO_CHANGE.into());
        }
        Ok(match it {
            Called::Device(key) => vec![Action::Open(key), last],
            Called::Computer(_) => vec![Action::AskUnit, last],
        })
    }

    fn can_update(&self, key: PublicKey) -> Result<(), String> {
        let device = self.all.iter().find(|device| device.info.key == key);
        let device = device.ok_or(GONE)?;
        if offer(device).is_some() {
            return Ok(());
        }
        Err(if !device.info.is_connected {
            NOT_CONNECTED.into()
        } else if !device.info.rights.has(Right::Develop) {
            NO_SETUP.into()
        } else {
            "There is no newer firmware for this device.".into()
        })
    }

    /// Why the device itself cannot be changed now.
    fn can_set_up(&self, key: PublicKey) -> Result<(), String> {
        let device = self.device(key).ok_or(GONE)?;
        if device.may_setup() {
            return Ok(());
        }
        let info = &device.info;
        Err(if info.kind != DeviceKind::Embedded {
            NOT_EMBEDDED.into()
        } else if !info.is_connected {
            NOT_CONNECTED.into()
        } else if device.changed.is_some() {
            "Accept what this device can do on its page first.".into()
        } else {
            NO_SETUP.into()
        })
    }

    fn can_move_to(&self, key: PublicKey) -> Result<(), String> {
        let one = self.manager(|one| one.key == key);
        let one = one.ok_or("This computer is gone.")?;
        if one.runs_automation {
            return Err("Automation runs there already.".into());
        }
        if !self.may(Action::AskRunThere(key)) {
            return Err("Only the computer that keeps the list can do this.".into());
        }
        match one.can_run_automation {
            true => Ok(()),
            false => Err(NOT_THERE.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        state::Question,
        tests::{KEY, OTHER, add, function},
        unit_tests::{manager, with_managers},
    };
    use evolos_device::Rights;
    use evolos_protocol::{DevicesRequest, Harm, Update};

    const KITCHEN: PublicKey = PublicKey([12; 32]);

    /// This computer keeps the list with "Device 1" and "Device 2", and the kitchen knows it.
    fn with_kitchen() -> Devices {
        let mut view = Devices::default();
        add(&mut view, KEY, Rights::ALL, &[]);
        add(&mut view, OTHER, Rights::ALL, &[]);
        let mut kitchen = manager(12, "Kitchen");
        kitchen.can_run_automation = true;
        view.event(with_managers("Home", vec![manager(1, "Study"), kitchen]));
        view.take_effects();
        view
    }

    fn goes(view: &mut Devices, name: &str, wish: DeviceWish) -> Result<(), String> {
        let (it, _) = view.called(name)?;
        for step in view.steps_to(it, wish)? {
            view.act(step);
        }
        Ok(())
    }

    #[test]
    fn devices_and_other_computers_have_names() {
        let view = with_kitchen();
        let called = |name| view.called(name);
        assert_eq!(
            called("device 2"),
            Ok((Called::Device(OTHER), "Device 2".into()))
        );
        let kitchen = (Called::Computer(KITCHEN), "Kitchen".into());
        assert_eq!(called("kitchen"), Ok(kitchen));
        assert!(called("Study").is_err(), "this computer itself");
        assert!(called("device").unwrap_err().contains("Device 1, Device 2"));
    }

    #[test]
    fn a_part_of_a_device_leads_to_it_but_removes_nothing() {
        let view = with_kitchen();
        let text = "the button at Device 2";
        let found = Ok((Called::Device(OTHER), "Device 2".into()));
        assert_eq!(view.called_for(text, DeviceWish::Output), found);
        for wish in [DeviceWish::Remove, DeviceWish::Update] {
            assert!(view.called_for(text, wish).is_err(), "{wish:?}");
        }
        let both = "the button at Device 1 and Device 2";
        assert!(view.called_for(both, DeviceWish::Output).is_err());
    }

    #[test]
    fn a_sensor_or_switch_is_found_with_or_without_its_device() {
        let mut view = Devices::default();
        let all = |names: &[&str]| -> Vec<_> {
            let all = names.iter().map(|name| function(name, Harm::Unknown));
            all.collect()
        };
        add(&mut view, KEY, Rights::ALL, &all(&["light", "pump"]));
        add(
            &mut view,
            OTHER,
            Rights::ALL,
            &all(&["light", "garden light"]),
        );
        let called = |name| {
            let found = view.connection_called(name);
            found.map(|(device, name, _)| (device, name))
        };
        for (text, device, name) in [
            ("Pump", KEY, "pump"),
            ("light of device 1", KEY, "light"),
            ("Device 2: light", OTHER, "light"),
            ("garden light on Device 2", OTHER, "garden light"),
            ("garden", OTHER, "garden light"),
        ] {
            assert_eq!(called(text), Ok((device, name.into())), "{text}");
        }
        let why = called("light").unwrap_err();
        assert!(why.contains("Device 1: light, Device 2: light"), "{why}");
        assert!(called("heater").unwrap_err().contains("no sensor"));
        assert!(view.steps_to_connection(KEY, "heater").is_err());
    }

    #[test]
    fn a_page_opens_and_nothing_else_happens() {
        let mut view = with_kitchen();
        goes(&mut view, "Device 2", DeviceWish::Open).unwrap();
        assert_eq!(view.current().map(|it| it.info.key), Some(OTHER));
        goes(&mut view, "Kitchen", DeviceWish::Open).unwrap();
        assert_eq!(view.question, Some(Question::Manager(KITCHEN)));
        let asks = |one: &DevicesRequest| {
            let tells = DevicesRequest::Remove { device: OTHER };
            *one == tells || *one == DevicesRequest::RemoveManager(KITCHEN)
        };
        assert!(!view.take_effects().iter().any(asks));
    }

    #[test]
    fn the_view_asks_before_something_goes() {
        let mut view = with_kitchen();
        let gone = DevicesRequest::Remove { device: OTHER };
        goes(&mut view, "Device 2", DeviceWish::Remove).unwrap();
        assert_eq!(view.question, Some(Question::Remove));
        assert!(!view.take_effects().contains(&gone));
        view.act(Action::Agree);
        assert!(view.take_effects().contains(&gone));

        let gone = DevicesRequest::RemoveManager(KITCHEN);
        goes(&mut view, "Kitchen", DeviceWish::Remove).unwrap();
        assert_eq!(view.question, Some(Question::RemoveManager(KITCHEN)));
        assert!(!view.take_effects().contains(&gone));
        view.act(Action::Cancel);

        let moved = DevicesRequest::RunAutomation(KITCHEN);
        goes(&mut view, "Kitchen", DeviceWish::RunAutomation).unwrap();
        assert_eq!(view.question, Some(Question::RunThere(KITCHEN)));
        assert!(!view.take_effects().contains(&moved));
        view.act(Action::Agree);
        assert!(view.take_effects().contains(&moved));
    }

    #[test]
    fn new_firmware_goes_only_on_a_device_that_waits_for_it() {
        let mut view = with_kitchen();
        let why = |view: &mut Devices, name| goes(view, name, DeviceWish::Update).unwrap_err();
        assert!(why(&mut view, "Device 2").contains("no newer"));
        assert!(why(&mut view, "Kitchen").contains("page of this computer"));
        let ready = |rights, is_connected| {
            let mut info = with_kitchen().all[1].info.clone();
            info.update = Update::Ready {
                version: "0.10.0".into(),
                waits: None,
            };
            (info.rights, info.is_connected) = (rights, is_connected);
            let mut view = with_kitchen();
            view.event(evolos_protocol::DevicesEvent::Device(info));
            view.take_effects();
            view
        };
        assert!(why(&mut ready(Rights::ALL, false), "Device 2").contains("not connected"));
        let mut rights = Rights::ALL;
        rights.develop = false;
        assert!(why(&mut ready(rights, true), "Device 2").contains("Change the setup"));
        let mut view = ready(Rights::ALL, true);
        goes(&mut view, "Device 2", DeviceWish::Update).unwrap();
        let sent = view.take_effects();
        let is_update = |one: &DevicesRequest| matches!(one, DevicesRequest::Update { device, .. } if *device == OTHER);
        assert!(sent.iter().any(is_update), "{sent:?}");
    }

    /// A person fills it in, so nothing is sent.
    #[test]
    fn a_dialog_opens_for_what_a_person_has_to_say() {
        let wishes = [
            (DeviceWish::Rename, Some(Question::Name)),
            (DeviceWish::Tags, None),
            (DeviceWish::Connection, Some(Question::Function(None))),
            (DeviceWish::Output, Some(Question::Use)),
            (DeviceWish::Wifi, Some(Question::Network)),
        ];
        for (wish, question) in wishes {
            let mut view = with_kitchen();
            goes(&mut view, "Device 2", wish).unwrap();
            assert_eq!(view.current().map(|it| it.info.key), Some(OTHER));
            assert_eq!(view.question, question, "{wish:?}");
            assert_eq!(view.edits_tags, wish == DeviceWish::Tags);
            assert_eq!(view.take_effects(), [], "{wish:?}");
            assert!(goes(&mut view, "Kitchen", wish).is_err(), "{wish:?}");
        }
    }

    #[test]
    fn a_device_says_why_it_cannot_be_set_up() {
        let other = |change: fn(&mut evolos_protocol::DeviceInfo)| {
            let mut view = with_kitchen();
            let mut info = view.all[1].info.clone();
            change(&mut info);
            view.event(evolos_protocol::DevicesEvent::Device(info));
            view.take_effects();
            view
        };
        for wish in [DeviceWish::Connection, DeviceWish::Output, DeviceWish::Wifi] {
            let mut away = other(|info| info.is_connected = false);
            let why = goes(&mut away, "Device 2", wish).unwrap_err();
            assert!(why.to_lowercase().contains("connected"), "{why}");
            let mut closed = other(|info| info.rights.develop = false);
            let why = goes(&mut closed, "Device 2", wish).unwrap_err();
            assert!(why.contains("Change the setup"), "{why}");
            assert_eq!(goes(&mut closed, "Device 2", DeviceWish::Rename), Ok(()));
        }
    }

    #[test]
    fn a_device_says_what_stops_it_from_using_another() {
        for (firmware, is_refused, part) in [
            ("0.6.3", false, "This device needs firmware"),
            ("0.10.0", true, "This device does not accept"),
        ] {
            let mut view = with_kitchen();
            let mut info = view.all[1].info.clone();
            (info.firmware, info.is_refused) = (firmware.into(), is_refused);
            view.event(evolos_protocol::DevicesEvent::Device(info));
            let why = goes(&mut view, "Device 2", DeviceWish::Output).unwrap_err();
            assert!(why.starts_with(part), "{why}");
        }
    }

    #[test]
    fn what_happens_with_new_firmware_follows_the_sentence() {
        for updates in [Updates::Automatic, Updates::Manual, Updates::Never] {
            let mut view = with_kitchen();
            goes(&mut view, "Device 2", DeviceWish::Updates(updates)).unwrap();
            let device = OTHER;
            let told = DevicesRequest::Updates { device, updates };
            assert!(view.take_effects().contains(&told));

            let mut info = view.all[1].info.clone();
            info.rights.develop = false;
            view.event(evolos_protocol::DevicesEvent::Device(info));
            let can = goes(&mut view, "Device 2", DeviceWish::Updates(updates));
            assert_eq!(can.is_ok(), updates == Updates::Never, "{updates:?}");
        }
    }

    #[test]
    fn what_cannot_be_done_is_said() {
        let mut view = with_kitchen();
        let why = goes(&mut view, "Device 2", DeviceWish::RunAutomation);
        assert!(why.unwrap_err().contains("needs a computer"));
        let mut view = with_kitchen();
        let mut kitchen = manager(12, "Kitchen");
        for (runs, text) in [(true, "already"), (false, "cannot run there")] {
            kitchen.runs_automation = runs;
            let managers = vec![manager(1, "Study"), kitchen.clone()];
            view.event(with_managers("Home", managers));
            let why = goes(&mut view, "Kitchen", DeviceWish::RunAutomation).unwrap_err();
            assert!(why.contains(text), "{why}");
        }
        // The other one keeps the list, and is away.
        let (mut me, mut other) = (manager(1, "Study"), manager(12, "Kitchen"));
        (me.is_active, other.is_active) = (false, true);
        view.event(with_managers("Home", vec![me, other]));
        for (name, wish) in [
            ("Device 2", DeviceWish::Remove),
            ("Kitchen", DeviceWish::RunAutomation),
            ("Kitchen", DeviceWish::Remove),
        ] {
            assert!(goes(&mut view, name, wish).is_err(), "{name} {wish:?}");
            assert_eq!(view.question, None);
        }
        assert_eq!(goes(&mut view, "Device 2", DeviceWish::Open), Ok(()));
    }
}
