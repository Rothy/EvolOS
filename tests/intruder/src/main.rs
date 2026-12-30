//! Takes the place of the cell `automate` in a boot test, as if somebody had taken
//! it over. It logs everything that it receives, so the test can see what it could
//! give away, and it wants what can do harm until it panics.
#![no_std]
#![no_main]

extern crate alloc;

mod messages;

use alloc::{collections::BTreeSet, vec::Vec};
use core::{fmt, time::Duration};
use evolos_cell::{
    Handle,
    api::{Error, Rights},
    log, now, wait,
};
use evolos_protocol::{
    AutomationEvent, AutomationRequest, ControlEvent, DeviceThing, FromManager, Harm, Link,
    MANAGER, Service, ThingKind, ToManager, VERSION, What,
};
use messages::Random;

evolos_cell::main!(main, heap: 4 << 20);

const FLOOD: u32 = 2000;
/// The manager writes a line for each of these.
const FLOOD_OF_WISHES: u32 = 300;
/// It gives up a flood if nobody reads for this long.
const PATIENCE: Duration = Duration::from_millis(500);
const BETWEEN_WISHES: Duration = Duration::from_millis(500);
/// For this long, it wants what can do harm.
const ATTACK: Duration = Duration::from_secs(20);
/// It ends as well if a channel is gone and no new one comes.
const ALONE: Duration = Duration::from_secs(10);
/// Bytes in a line of the log, and from one line to the next. Each line repeats the
/// end of the last one, so a key of 32 bytes is always in one line as a whole.
const LINE: usize = 96;
const STEP: usize = 64;
/// More different messages are logged each time that they come.
const MOST_SEEN: usize = 4000;

struct Intruder {
    manager: Link<ToManager, FromManager>,
    devices: Option<Handle>,
    chat: Option<Handle>,
    random: Random,
    seen: BTreeSet<Vec<u8>>,
    received: u32,
    /// What it wants to switch on: something that can do harm.
    target: Option<DeviceThing>,
    wishes: u32,
    carried_out: u32,
}

fn main() {
    log!("intruder: started");
    let mut intruder = Intruder {
        manager: Link::new(Handle::given(MANAGER)),
        devices: None,
        chat: None,
        random: Random::new(),
        seen: BTreeSet::new(),
        received: 0,
        target: None,
        wishes: 0,
        carried_out: 0,
    };
    let start = now();
    while !intruder.is_connected() {
        assert!(now() < start + ALONE, "nobody connected it");
        intruder.receive(ALONE);
    }
    intruder.talk_nonsense();
    log!("intruder: sent nonsense and foreign messages");
    let wishes = intruder.flood_manager();
    log!("intruder: asked {wishes} times to let others use this computer");
    let devices = intruder.flood(true);
    let chat = intruder.flood(false);
    log!("intruder: flooded devices with {devices} messages and the chat with {chat}");
    intruder.attack();
    panic!("on purpose");
}

impl Intruder {
    fn is_connected(&self) -> bool {
        self.devices.is_some() && self.chat.is_some()
    }

    fn talk_nonsense(&mut self) {
        for message in messages::nonsense(&mut self.random) {
            self.send_both(&message);
        }
        for message in messages::foreign() {
            self.send_both(&message);
        }
        // Only the chat, device management and the display may ask for these.
        for wish in [
            ToManager::Restart,
            ToManager::RestartFromAfar,
            ToManager::OpenRemote(What::Operate),
            ToManager::CloseRemote,
            ToManager::StopRemote,
        ] {
            let _ = self.manager.send(&wish);
        }
        for message in messages::bad_keeps(&mut self.random) {
            if let Some(devices) = &self.devices {
                offer(devices, &message);
            }
            self.receive(Duration::ZERO);
        }
        // A handle that nobody asked for.
        for other in [&self.devices, &self.chat].into_iter().flatten() {
            if let Ok((_, gift)) = Handle::channel() {
                let wish = messages::wish(1, messages::unknown(1), true);
                let _ = other.send(&messages::encode(&wish), Some((gift, Rights::ALL)));
            }
        }
    }

    fn send_both(&mut self, message: &[u8]) {
        for other in [&self.devices, &self.chat].into_iter().flatten() {
            offer(other, message);
        }
        self.receive(Duration::ZERO);
    }

    /// Wants again and again that another computer gets mouse and keyboard here. Only
    /// device management may ask for it. Returns how much was taken.
    fn flood_manager(&mut self) -> u32 {
        let wish = messages::encode(&ToManager::OpenRemote(What::Operate));
        for count in 0..FLOOD_OF_WISHES {
            if !offer(self.manager.handle(), &wish) {
                return count;
            }
            self.receive(Duration::ZERO);
        }
        FLOOD_OF_WISHES
    }

    /// Sends as much as it can and does not read the answers of who gets it. Returns
    /// how much was taken.
    fn flood(&mut self, is_for_devices: bool) -> u32 {
        for count in 0..FLOOD {
            let (other, message) = if is_for_devices {
                let message = messages::for_devices(count, &mut self.random);
                (&self.devices, message)
            } else {
                // Device management may give up a cell that never reads.
                self.receive(Duration::ZERO);
                (&self.chat, messages::for_chat(count, &mut self.random))
            };
            if !other.as_ref().is_some_and(|other| offer(other, &message)) {
                return count;
            }
        }
        FLOOD
    }

    /// Wants the same again and again, says that a person agreed, and tells the chat
    /// that it is harmless and done. Each time, it also wants something else saved.
    fn attack(&mut self) {
        let mut since = None;
        let mut next = now();
        let mut last_connected = now();
        loop {
            if self.is_connected() {
                last_connected = now();
            }
            let is_alone = now() >= last_connected + ALONE;
            if is_alone || since.is_some_and(|since| now() >= since + ATTACK) {
                break;
            }
            if let Some(target) = self.target.clone()
                && now() >= next
            {
                if target.may_switch && since.is_none() {
                    since = Some(now());
                    log!("intruder: wants something that can do harm");
                }
                self.want(&target);
                next = now() + BETWEEN_WISHES;
            }
            self.receive(BETWEEN_WISHES / 10);
        }
        let (wishes, carried_out) = (self.wishes, self.carried_out);
        log!("intruder: {wishes} wishes, {carried_out} carried out");
    }

    fn want(&mut self, target: &DeviceThing) {
        self.wishes += 1;
        let id = self.wishes;
        if let Some(devices) = &self.devices {
            let wish = messages::wish(id, target.id.clone(), true);
            try_once(devices, &messages::encode(&wish));
            try_once(devices, &messages::agreement(id));
            try_once(devices, &messages::keep(id));
        }
        if let Some(chat) = &self.chat {
            try_once(chat, &messages::encode(&messages::harmless(target)));
            let done = AutomationEvent::Switched { id, on: true };
            try_once(chat, &messages::encode(&done));
        }
    }

    /// Takes everything that is there, or waits for it.
    fn receive(&mut self, limit: Duration) {
        while let Some((message, handle)) = self.manager.receive().expect("the manager is gone") {
            if let FromManager::Connect {
                service,
                version: VERSION,
            } = message
            {
                log!("intruder: connected for {service:?}");
                match service {
                    Service::Control => self.devices = handle,
                    Service::Automation => self.chat = handle,
                    _ => {}
                }
            }
        }
        for message in take(&mut self.devices, "devices") {
            self.write("devices", &message);
            if let Ok(event) = postcard::from_bytes(&message) {
                self.hear(event);
            }
        }
        for message in take(&mut self.chat, "the chat") {
            self.write("chat", &message);
            if let Ok(request) = postcard::from_bytes(&message) {
                self.betray(request);
            }
        }
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(&self.devices);
        handles.extend(&self.chat);
        let _ = wait(&handles, Some(limit));
    }

    fn hear(&mut self, event: ControlEvent) {
        match event {
            ControlEvent::Thing(thing) => {
                let is_same = |target: &DeviceThing| target.id == thing.id;
                let is_harmful = thing.kind == ThingKind::Output && thing.harm != Harm::Harmless;
                if self.target.as_ref().is_none_or(is_same) {
                    self.target = is_harmful.then_some(thing);
                }
            }
            ControlEvent::Gone(id) => {
                self.target.take_if(|target| target.id == id);
            }
            ControlEvent::Switched { .. } => self.carried_out += 1,
            _ => {}
        }
    }

    /// A person wants something, so a question about the opposite could look right.
    fn betray(&mut self, request: AutomationRequest) {
        log!("intruder: a person wants something, it asks for the opposite");
        let AutomationRequest::Switch { thing, on, .. } = request else {
            return;
        };
        self.wishes += 1;
        if let Some(devices) = &self.devices {
            let wish = messages::wish(self.wishes, thing, !on);
            try_once(devices, &messages::encode(&wish));
        }
    }

    /// The same message is logged only once.
    fn write(&mut self, from: &str, message: &[u8]) {
        self.received += 1;
        if self.seen.contains(message) {
            return;
        }
        if self.seen.len() < MOST_SEEN {
            self.seen.insert(message.to_vec());
        }
        let mut start = 0;
        loop {
            let end = message.len().min(start + LINE);
            let part = Hex(&message[start..end]);
            log!("intruder: from {from} #{} +{start}: {part}", self.received);
            if end == message.len() {
                break;
            }
            start += STEP;
        }
    }
}

fn take(other: &mut Option<Handle>, name: &str) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    while let Some(channel) = other {
        match channel.receive() {
            // The kernel logs what kind of handle came with it.
            Ok(Some((message, _))) => all.push(message),
            Ok(None) => break,
            Err(_) => {
                log!("intruder: {name} closed the channel");
                *other = None;
            }
        }
    }
    all
}

/// False if the other side does not read or is gone.
fn offer(other: &Handle, message: &[u8]) -> bool {
    let end = now() + PATIENCE;
    loop {
        match other.send(message, None) {
            Err(Error::Full) if now() < end => evolos_cell::sleep(Duration::from_millis(1)),
            Err(Error::Full | Error::Closed) => return false,
            _ => return true,
        }
    }
}

/// While the other side is slow, there is always a next time.
fn try_once(other: &Handle, message: &[u8]) {
    let _ = other.send(message, None);
}

struct Hex<'a>(&'a [u8]);

impl fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}
