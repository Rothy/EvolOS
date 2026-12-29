//! The card as the rest of EvolOS sees it: requests of the cell `wifi`, events
//! for it, and frames of the network.

use crate::bytes::u32_at;
use crate::card::{Card, is_name};
use crate::commands;
use crate::frames::{Content, Frame, HEADER, Way, about_keys, describe, pack};
use crate::hardware::{Host, millis};
use crate::ring::Packet;
use crate::scan::scan;
use crate::station::{Beat, COUNTERS, Connection, PATIENCE, has_ended, missed, safe_rate};
use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::Memory;
use evolos_protocol::{
    FrameJoin, FramePart, RadioEvent, RadioKeyKind, RadioRequest, Station, split_frame,
};

/// A card with all channels is done long before.
const SCAN_LIMIT: Duration = millis(14_000);
/// The last word about a scan comes right after the last round.
const LAST_WORD: Duration = millis(200);
/// Beacons that may be missing in a row.
const MISSING: u32 = 20;
/// Smaller changes of the signal are noise.
const STEP: u8 = 3;
/// More than this waits only while the other side does not listen.
const MAX_EVENTS: usize = 256;
const MAX_RECEIVED: usize = 256;

pub struct Radio<R, H: Host> {
    card: Card<R, H>,
    connection: Option<Connection>,
    /// The card listens on all channels, at most until then.
    scan: Option<Duration>,
    /// Data may pass.
    is_open: bool,
    /// The card has to know enough about the access point until then.
    patience: Option<Duration>,
    signal: Option<i8>,
    told: Option<i8>,
    last: [Option<u16>; COUNTERS],
    events: VecDeque<RadioEvent>,
    received: VecDeque<Vec<u8>>,
    frames: FrameJoin,
    eapols: FrameJoin,
}

impl<R: Memory, H: Host> Radio<R, H> {
    /// Starts the card, or says why it does not work.
    pub fn start(registers: R, host: H, device: u16) -> Result<Self, String> {
        let card = Card::start(registers, host, device)?;
        Ok(Radio {
            card,
            connection: None,
            scan: None,
            is_open: false,
            patience: None,
            signal: None,
            told: None,
            last: [None; COUNTERS],
            events: VecDeque::new(),
            received: VecDeque::new(),
            frames: FrameJoin::default(),
            eapols: FrameJoin::default(),
        })
    }

    pub fn address(&self) -> [u8; 6] {
        self.card.address
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn stop(&self) {
        self.card.stop();
    }

    pub fn next_event(&mut self) -> Option<RadioEvent> {
        self.events.pop_front()
    }

    /// A frame of the network, as Ethernet has it.
    pub fn receive(&mut self) -> Option<Vec<u8>> {
        self.received.pop_front()
    }

    fn now(&self) -> Duration {
        self.card.hardware.host.now()
    }

    fn tell(&mut self, event: RadioEvent) {
        let can_wait = matches!(event, RadioEvent::Heard { .. } | RadioEvent::Eapol(_));
        if self.events.len() < MAX_EVENTS || !can_wait {
            self.events.push_back(event);
        }
    }

    /// An error means that the card has to start again.
    pub fn request(&mut self, request: RadioRequest) -> Result<(), String> {
        match request {
            RadioRequest::Scan { name } => self.look_around(&name)?,
            RadioRequest::Tune(station) => self.tune(station)?,
            RadioRequest::Send(part) => {
                if let Some(frame) = self.frames.add(part) {
                    self.send_management(&frame)?;
                }
            }
            RadioRequest::Eapol(part) => {
                if let Some(content) = self.eapols.add(part) {
                    self.send_keys(&content);
                }
            }
            RadioRequest::Associated { number } => {
                self.patience = Some(self.now() + PATIENCE);
                if let Some(connection) = &mut self.connection {
                    connection.accepted(&mut self.card, number)?;
                }
            }
            RadioRequest::Key(key) => {
                if let Some(connection) = &mut self.connection {
                    connection.add_key(&mut self.card, &key)?;
                }
            }
            RadioRequest::Open => self.is_open = self.connection.is_some(),
            RadioRequest::Leave => self.leave()?,
        }
        Ok(())
    }

    fn look_around(&mut self, name: &[u8]) -> Result<(), String> {
        self.end_scan()?;
        let is_joining = self.connection.as_ref().is_some_and(|it| !it.is_settled);
        if is_joining || name.len() > evolos_protocol::MAX_NETWORK_NAME {
            self.tell(RadioEvent::ScanDone);
            return Ok(());
        }
        let is_joined = self.connection.is_some();
        let order = scan(self.card.address, &self.card.channels, name, is_joined);
        self.card.command(commands::SCAN, &order)?;
        self.scan = Some(self.now() + SCAN_LIMIT);
        Ok(())
    }

    fn end_scan(&mut self) -> Result<(), String> {
        if self.scan.take().is_some() {
            self.card.command(commands::END_SCAN, &[0; 8])?;
            // Its last word must not end the next scan.
            self.forget_scan_done()?;
        }
        Ok(())
    }

    fn forget_scan_done(&mut self) -> Result<(), String> {
        let is_done = |packet: &Packet| is_name(packet, commands::SCAN_DONE);
        self.card.forget(LAST_WORD, is_done)
    }

    fn leave(&mut self) -> Result<(), String> {
        self.is_open = false;
        self.patience = None;
        self.signal = None;
        self.told = None;
        self.last = [None; COUNTERS];
        self.received.clear();
        self.frames = FrameJoin::default();
        self.eapols = FrameJoin::default();
        match self.connection.take() {
            Some(connection) => connection.leave(&mut self.card),
            None => Ok(()),
        }
    }

    fn tune(&mut self, station: Station) -> Result<(), String> {
        self.end_scan()?;
        self.leave()?;
        self.connection = Connection::tune(&mut self.card, station)?;
        let worked = self.connection.is_some();
        self.tell(RadioEvent::Tuned(worked));
        Ok(())
    }

    fn send_management(&mut self, frame: &[u8]) -> Result<(), String> {
        let Some(connection) = &mut self.connection else {
            return Ok(());
        };
        let Some((header, content)) = frame.split_first_chunk::<HEADER>() else {
            return Ok(());
        };
        connection.stay(&mut self.card)?;
        if self.card.rings.has_room() {
            let way = Way {
                rate: Some(safe_rate(&connection.station)),
                is_urgent: false,
            };
            self.hand_over(header, content, way);
        }
        Ok(())
    }

    fn send_keys(&mut self, content: &[u8]) {
        let Some(connection) = &self.connection else {
            return;
        };
        let (own, access_point) = (self.card.address, connection.station.address);
        let is_protected = connection.has_key(RadioKeyKind::Pairwise);
        let way = Way {
            rate: Some(safe_rate(&connection.station)),
            is_urgent: true,
        };
        let frame = about_keys(content, own, access_point);
        let frame = pack(&frame, own, access_point, is_protected);
        if let Some((header, content)) = frame.filter(|_| self.card.rings.has_room()) {
            self.hand_over(&header, &content, way);
        }
    }

    fn hand_over(&mut self, header: &[u8; HEADER], content: &[u8], way: Way) {
        let is_new = self.card.hardware.is_new;
        let head = describe(is_new, header, content.len(), way);
        self.card.send((&head, content), HEADER + content.len());
    }

    /// Sends a frame of the network. False if there is no room now.
    pub fn send(&mut self, ethernet: &[u8]) -> bool {
        let connection = self.connection.as_ref();
        let Some(connection) = connection.filter(|it| it.is_settled && self.is_open) else {
            // It is lost, as with a cable that is not plugged in.
            return true;
        };
        if !self.card.rings.has_room() {
            return false;
        }
        let is_protected = connection.has_key(RadioKeyKind::Pairwise);
        let access_point = connection.station.address;
        if let Some((header, content)) =
            pack(ethernet, self.card.address, access_point, is_protected)
        {
            self.hand_over(&header, &content, Way::default());
        }
        true
    }

    /// Does what is due. An error means that the card has to start again.
    pub fn work(&mut self) -> Result<(), String> {
        self.card.look()?;
        while let Some(packet) = self.card.next_packet() {
            self.handle(packet)?;
        }
        if self.scan.is_some_and(|end| end <= self.now()) {
            self.end_scan()?;
            self.tell(RadioEvent::ScanDone);
        }
        let is_settled = self.connection.as_ref().is_some_and(|it| it.is_settled);
        if self.patience.is_some_and(|end| end <= self.now()) {
            self.patience = None;
            if !is_settled {
                self.tell(RadioEvent::Lost);
            }
        }
        Ok(())
    }

    fn handle(&mut self, packet: Packet) -> Result<(), String> {
        let is = |name| is_name(&packet, name);
        let data = &packet.data;
        if is(commands::RECEIVED) {
            if let Some(frame) = Frame::read(data, self.card.hardware.is_new) {
                self.hear(frame)?;
            }
        } else if is(commands::SCAN_DONE) {
            if self.scan.take().is_some() {
                self.tell(RadioEvent::ScanDone);
            }
        } else if is(commands::SCAN_ROUND_DONE) {
            let soon = self.now() + LAST_WORD;
            self.scan = self.scan.map(|end| end.min(soon));
        } else if is(commands::STAYS_ON_CHANNEL) {
            if let Some(connection) = &mut self.connection
                && has_ended(data)
            {
                connection.stays = false;
            }
        } else if is(commands::MISSED_BEACONS) || is(commands::NEW_MISSED_BEACONS) {
            if missed(data) > MISSING {
                self.lose();
            }
        } else if is(commands::CHANNEL_CHANGES) {
            self.lose();
        } else if is(commands::TOO_HOT) {
            let degrees = u32_at(data, 0).unwrap_or(0) as u16;
            return Err(alloc::format!("is too hot, it says {degrees} °C"));
        }
        Ok(())
    }

    fn lose(&mut self) {
        if self.connection.as_ref().is_some_and(|it| it.is_settled) {
            self.tell(RadioEvent::Lost);
        }
    }

    fn hear(&mut self, frame: Frame) -> Result<(), String> {
        let own = self.card.address;
        let station = self.connection.as_ref().map(|it| it.station.address);
        let is_ours = station.is_some_and(|address| frame.is_from(address));
        if frame.is_about_network() {
            if is_ours && frame.is_beacon() {
                self.keep_time(&frame)?;
            }
            if self.scan.is_some() {
                self.pass_on(&frame, false);
            }
            return Ok(());
        }
        let Some(connection) = &mut self.connection else {
            return Ok(());
        };
        if !is_ours || !frame.is_for(own) {
            return Ok(());
        }
        let Some(is_safe) = frame.check(&mut connection.keys) else {
            return Ok(());
        };
        if frame.is_again(&mut self.last) {
            return Ok(());
        }
        if !frame.is_data() {
            self.pass_on(&frame, is_safe);
            return Ok(());
        }
        // From the first key on, everything has to come with one.
        if !is_safe && !connection.keys.is_empty() {
            return Ok(());
        }
        match frame.unpack(own) {
            Some(Content::Keys(content)) => {
                for part in split_frame(&content) {
                    self.tell(RadioEvent::Eapol(part));
                }
            }
            Some(Content::Ethernet(frame))
                if self.is_open && self.received.len() < MAX_RECEIVED =>
            {
                self.received.push_back(frame);
            }
            _ => {}
        }
        Ok(())
    }

    fn keep_time(&mut self, frame: &Frame) -> Result<(), String> {
        let signal = match self.signal {
            Some(before) => ((i16::from(before) * 3 + i16::from(frame.signal)) / 4) as i8,
            None => frame.signal,
        };
        self.signal = Some(signal);
        if self.told.is_none_or(|told| told.abs_diff(signal) >= STEP) {
            self.told = Some(signal);
            self.tell(RadioEvent::Signal(signal));
        }
        match (
            &mut self.connection,
            Beat::read(frame.content(), frame.card_time),
        ) {
            (Some(connection), Some(beat)) => connection.heard_beacon(&mut self.card, beat),
            _ => Ok(()),
        }
    }

    fn pass_on(&mut self, frame: &Frame, safe: bool) {
        for part in split_frame(&frame.bytes) {
            self.tell(self::heard(frame, safe, part));
        }
    }
}

fn heard(frame: &Frame, safe: bool, part: FramePart) -> RadioEvent {
    RadioEvent::Heard {
        channel: frame.channel,
        signal: frame.signal,
        safe,
        part,
    }
}

#[cfg(test)]
mod tests;
