//! What is known about each device at the cable, and what the chat was told about it.
//! A yes of a person counts only for exactly that.

use alloc::{borrow::ToOwned, boxed::Box, collections::BTreeMap, string::String, vec::Vec};
use core::time::Duration;

use evolos_device::{Function, PublicKey};
use evolos_protocol::{
    DevicesEvent, Measured, Met, PairWifi, PairingProblem, Plugged, PluggedState, SerialEvent,
    SerialRequest,
};

use crate::{
    Devices,
    meeting::{End, Heard, Meeting, Said},
    pairing::Wanted,
    plugged::Told,
};

#[derive(Default)]
pub struct Arrivals {
    all: BTreeMap<u32, Arrival>,
    /// The last [`Met::number`], over all ports.
    number: u32,
}

#[derive(Default)]
struct Arrival {
    /// A keyboard or a mouse is or was at the same port of this PC.
    is_beside_input: bool,
    talk: Talk,
}

#[derive(Default)]
enum Talk {
    /// There is nobody to talk to, it did not answer, or it is paired by now.
    #[default]
    None,
    Due,
    Runs(Box<Meeting>),
    Over {
        said: Box<Said>,
        /// What the chat was told last.
        shown: Option<Box<Met>>,
    },
}

/// What a person agreed to, and what counts for pairing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Agreed {
    /// Only the device with this key. `None` if the person was shown nothing about it.
    pub key: Option<PublicKey>,
    /// These need no further yes.
    pub functions: Vec<Function>,
    /// `None` if it is in the list already, and only gets its Wi-Fi.
    pub name: Option<String>,
}

/// Why nothing happens, and what the chat has to hear first.
pub type Refused = (PairingProblem, Option<Box<Met>>);

impl Arrivals {
    /// The chat hears this about a port.
    pub fn plugged(&mut self, plugged: &Plugged) {
        let arrival = self.all.entry(plugged.port).or_default();
        // Behind a bridge, there can be another device by now.
        arrival.talk = match plugged.state {
            PluggedState::Embedded { .. } => Talk::Due,
            _ => Talk::None,
        };
    }

    pub fn unplugged(&mut self, port: u32) {
        self.all.remove(&port);
    }

    /// The driver is gone. The numbers go on, because a yes to an older one can still
    /// be on its way.
    pub fn all_unplugged(&mut self) {
        self.all.clear();
    }

    pub fn beside_input(&mut self, port: u32, devices: &Devices) -> Option<DevicesEvent> {
        // It belongs to a port that is there.
        self.all.get_mut(&port)?.is_beside_input = true;
        self.show(port, devices).map(DevicesEvent::Met)
    }

    /// Ends the talk at this port, because somebody else needs it. It begins anew
    /// later.
    pub fn give_way(&mut self, port: u32) -> Option<SerialRequest> {
        let talk = &mut self.all.get_mut(&port)?.talk;
        let Talk::Runs(meeting) = talk else {
            return None;
        };
        let close = meeting.stop();
        *talk = Talk::Due;
        Some(close)
    }

    /// Another device than the one of the talk is there.
    pub fn forget(&mut self, port: u32) {
        if let Some(arrival) = self.all.get_mut(&port) {
            arrival.talk = Talk::Due;
        }
    }

    /// It is in the list now, and nobody is asked again until it is plugged in anew.
    pub fn paired(&mut self, port: u32) {
        if let Some(arrival) = self.all.get_mut(&port) {
            arrival.talk = Talk::None;
        }
    }

    /// `None` if nobody talks at this port.
    pub fn event(&mut self, event: &SerialEvent, port: u32, now: Duration) -> Option<Heard> {
        match &mut self.all.get_mut(&port)?.talk {
            Talk::Runs(meeting) => Some(meeting.event(event, now)),
            _ => None,
        }
    }

    /// What came out of a talk.
    pub fn heard(&mut self, port: u32, heard: Heard, devices: &Devices) -> Told {
        let is_over = heard.end.is_some();
        if let Some(end) = heard.end
            && let Some(arrival) = self.all.get_mut(&port)
        {
            arrival.talk = match end {
                End::Said(said) => Talk::Over { said, shown: None },
                End::Silent => Talk::None,
            };
        }
        let met = is_over.then(|| self.show(port, devices)).flatten();
        Told {
            driver: heard.driver,
            chat: met.into_iter().map(DevicesEvent::Met).collect(),
        }
    }

    /// Talks to whoever is new at a port that nobody uses.
    pub fn go_on(
        &mut self,
        is_free: impl Fn(u32) -> bool,
        devices: &Devices,
        now: Duration,
    ) -> Told {
        let mut told = Told::default();
        let ports: Vec<u32> = self.all.keys().copied().collect();
        for port in ports {
            let Some(arrival) = self.all.get_mut(&port) else {
                continue;
            };
            match &mut arrival.talk {
                Talk::Due if is_free(port) => {
                    let (meeting, open) = Meeting::new(port, now);
                    arrival.talk = Talk::Runs(meeting.into());
                    told.driver.push(open);
                }
                Talk::Runs(meeting) => {
                    let heard = meeting.time(now);
                    let more = self.heard(port, heard, devices);
                    told.driver.extend(more.driver);
                    told.chat.extend(more.chat);
                }
                _ => {}
            }
        }
        told
    }

    pub fn deadline(&self) -> Option<Duration> {
        let talks = self.all.values().filter_map(|arrival| match &arrival.talk {
            Talk::Runs(meeting) => Some(meeting.deadline()),
            _ => None,
        });
        talks.min()
    }

    /// For a new chat.
    pub fn show_all(&mut self, devices: &Devices) -> Vec<DevicesEvent> {
        let ports: Vec<u32> = self.all.keys().copied().collect();
        let all = ports.into_iter();
        let mets = all.filter_map(|port| self.show(port, devices));
        mets.map(DevicesEvent::Met).collect()
    }

    /// With a new number if anything is different from what the chat was told last.
    fn show(&mut self, port: u32, devices: &Devices) -> Option<Box<Met>> {
        let arrival = self.all.get_mut(&port)?;
        let Talk::Over { said, shown } = &mut arrival.talk else {
            return None;
        };
        let mut met = Met {
            port,
            number: shown.as_ref().map_or(0, |met| met.number),
            known: Some(said.key).filter(|key| devices.knows(*key)),
            measures: said.measures.clone(),
            steers: said.steers(),
            network: said.network.clone(),
            beside_input: arrival.is_beside_input,
        };
        if shown.as_deref() != Some(&met) {
            self.number = self.number.wrapping_add(1);
            met.number = self.number;
            *shown = Some(met.clone().into());
        }
        Some(met.into())
    }

    /// Compares what a person wants with what is true now.
    pub fn agree(&mut self, wanted: &Wanted, devices: &Devices) -> Result<Agreed, Refused> {
        let news = wanted.met.and_then(|_| self.show(wanted.port, devices));
        let arrival = self.all.get(&wanted.port);
        let (said, shown) = match arrival.map(|arrival| &arrival.talk) {
            Some(Talk::Over { said, shown }) => (Some(said), shown.as_ref()),
            _ => (None, None),
        };
        let shown = shown.filter(|met| Some(met.number) == wanted.met);
        let is_known = shown.is_some_and(|met| met.known.is_some());
        if shown.is_none() && wanted.met.is_some() || wanted.is_rejoin && !is_known {
            return Err((PairingProblem::Changed, news));
        }
        let is_beside = arrival.is_some_and(|arrival| arrival.is_beside_input);
        if is_beside && matches!(wanted.wifi, PairWifi::Known(_)) {
            return Err((PairingProblem::BesideInput, None));
        }
        let said = said.filter(|_| shown.is_some());
        let mut agreed = Agreed {
            key: said.map(|said| said.key),
            ..Agreed::default()
        };
        if !wanted.is_rejoin {
            let is_harmless = said.filter(|said| !said.steers());
            agreed.functions = is_harmless.map_or(Vec::new(), |said| said.functions.clone());
            agreed.name = Some(wanted.name.clone().unwrap_or_else(|| {
                let own = said.and_then(|said| devices.name(said.key));
                own.map_or_else(
                    || devices.free_name(kind(said.map_or(&[], |said| &said.measures))),
                    str::to_owned,
                )
            }));
        }
        Ok(agreed)
    }
}

/// What a person would call something that measures this.
fn kind(measures: &[Measured]) -> &'static str {
    let is_warmth = |one: &Measured| one.what == "temperature";
    if measures.iter().any(is_warmth) {
        return "Thermometer";
    }
    let mut kinds = measures.iter().filter_map(|one| {
        // Without the direction, such as in "rotation x".
        Some(match one.what.split(' ').next()? {
            "light" => "Light sensor",
            "pressure" => "Barometer",
            "acceleration" | "rotation" => "Motion sensor",
            "magnetism" => "Compass",
            _ => return None,
        })
    });
    kinds.next().unwrap_or("Device")
}
