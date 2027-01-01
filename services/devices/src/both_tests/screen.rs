//! What a person sees: every event of the devices service in the order in which it comes,
//! as strict as the view.

use std::collections::BTreeMap;

use evolos_device::PublicKey;
use evolos_protocol::{
    DeskState, DeviceInfo, DeviceWifi, DevicesEvent, FunctionInfo, IntroductionInfo, MoveState,
    Moving, UnitInfo, WifiRule,
};

use crate::Devices;

/// A device as a page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// Without the time of the last contact. It passes without a word.
    pub info: DeviceInfo,
    pub functions: Vec<FunctionInfo>,
    pub changed: bool,
}

/// What the whole list is like.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub folders: Vec<String>,
    pub devices: BTreeMap<[u8; 32], Shown>,
    pub introductions: Vec<IntroductionInfo>,
    pub rules: Vec<WifiRule>,
    pub wifi: BTreeMap<[u8; 32], DeviceWifi>,
    pub moving: Option<Moving>,
}

#[derive(Default)]
pub struct Screen {
    pub list: List,
    pub unit: Option<UnitInfo>,
    pub state: DeskState,
    /// Every state since a test looked last.
    pub states: Vec<DeskState>,
    /// The device whose page is open.
    pub page: Option<PublicKey>,
    /// How often something came for it.
    pub news: usize,
}

impl Screen {
    pub fn hear(&mut self, event: &DevicesEvent) {
        let list = &mut self.list;
        match event {
            DevicesEvent::Folders(folders) => list.folders = folders.clone(),
            DevicesEvent::Device(info) => {
                let info = without_time(info);
                let shown = Shown {
                    info,
                    functions: Vec::new(),
                    changed: false,
                };
                list.devices.insert(shown.info.key.0, shown);
            }
            DevicesEvent::Function {
                device,
                index,
                function,
            } => {
                // The view leaves out what does not come in order.
                let shown = list.devices.get_mut(&device.0).expect("its device");
                assert_eq!(usize::from(*index), shown.functions.len());
                shown.functions.push(function.clone());
            }
            DevicesEvent::Changed { device, .. } => {
                let shown = list.devices.get_mut(&device.0).expect("its device");
                assert_eq!(usize::from(shown.info.functions), shown.functions.len());
                shown.changed = true;
            }
            DevicesEvent::Removed(device) => {
                list.devices.remove(&device.0);
                list.wifi.remove(&device.0);
                if self.page == Some(*device) {
                    self.page = None;
                }
            }
            DevicesEvent::DeviceWifi(wifi) => {
                // The view shows the same for this as before the first word about it.
                if wifi.has.is_none() && wifi.state == MoveState::Still {
                    list.wifi.remove(&wifi.device.0);
                } else {
                    list.wifi.insert(wifi.device.0, wifi.clone());
                }
            }
            DevicesEvent::Moving(moving) => list.moving = Some(moving.clone()),
            DevicesEvent::Introduced(info) => {
                forget(&mut list.introductions, info);
                list.introductions.push(info.clone());
            }
            DevicesEvent::IntroductionEnded(what) => {
                list.introductions.retain(|one| one.introduction != *what);
            }
            DevicesEvent::WifiRules { first, rules, .. } => {
                if *first {
                    list.rules.clear();
                }
                list.rules.extend(rules.iter().cloned());
            }
            DevicesEvent::Unit(unit) => self.unit = unit.clone(),
            DevicesEvent::Desk(state) => {
                assert_ne!(*state, self.state, "it says only what is new");
                self.state = *state;
                self.states.push(*state);
                if matches!(state, DeskState::Away | DeskState::Older | DeskState::Newer) {
                    list.wifi.clear();
                    list.moving = None;
                }
            }
            DevicesEvent::Details { device, .. } => {
                self.news += usize::from(self.page == Some(*device));
            }
            _ => {}
        }
    }

    pub fn has(&self, device: PublicKey) -> bool {
        self.list.devices.contains_key(&device.0)
    }
}

fn forget(all: &mut Vec<IntroductionInfo>, info: &IntroductionInfo) {
    all.retain(|one| one.introduction != info.introduction);
}

fn without_time(info: &DeviceInfo) -> DeviceInfo {
    DeviceInfo {
        // Only that there was one.
        last_contact: info.last_contact.map(|_| Default::default()),
        ..info.clone()
    }
}

/// Everything about this list.
pub fn events_of(devices: &Devices) -> Vec<DevicesEvent> {
    let mut all = vec![DevicesEvent::Folders(devices.folders.clone())];
    for device in &devices.all {
        all.extend(device.show());
        all.push(DevicesEvent::DeviceWifi(device.wifi_now()));
    }
    all.extend(devices.introducing.show());
    all.extend(devices.wifi_rules.show());
    all.extend(devices.moving_now().map(DevicesEvent::Moving));
    all
}

impl List {
    /// What the computer that keeps the list has.
    pub fn of(devices: &Devices) -> List {
        let mut screen = Screen::default();
        events_of(devices).iter().for_each(|one| screen.hear(one));
        screen.list.sorted()
    }

    #[track_caller]
    pub fn assert_same(&self, other: &List, who: &str) {
        assert_eq!(self.folders, other.folders, "{who}");
        assert!(self.devices.keys().eq(other.devices.keys()), "{who}");
        for (key, device) in &self.devices {
            assert_eq!(device, &other.devices[key], "{who}");
        }
        assert_eq!(self.introductions, other.introductions, "{who}");
        assert_eq!(self.wifi, other.wifi, "{who}");
        assert_eq!(self, other, "{who}");
    }

    /// The order in which introductions came says nothing.
    pub fn sorted(mut self) -> List {
        let key = |one: &IntroductionInfo| {
            let what = &one.introduction;
            (what.asks.0, what.name.clone(), what.acts.0)
        };
        self.introductions.sort_by_key(key);
        self
    }
}
