//! The card as the rest of EvolOS sees it: requests of the cell `wifi`, events
//! for it, and frames of the network.

use crate::frames::{Content, Frame, HEADER, Way, about_keys, pack};
use crate::hardware::millis;
use crate::station::{Beat, COUNTERS, Connection, PATIENCE, safe_rate};
use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    FrameJoin, FramePart, RadioEvent, RadioKey, RadioKeyKind, RadioRequest, Station, split_frame,
};

/// A card with all channels is done long before.
pub const SCAN_LIMIT: Duration = millis(14_000);
/// The last word about a scan comes right after the last round.
pub const LAST_WORD: Duration = millis(200);
/// Beacons that may be missing in a row.
pub const MISSING: u32 = 20;
/// Smaller changes of the signal are noise.
const STEP: u8 = 3;
/// More than this waits only while the other side does not listen.
const MAX_EVENTS: usize = 256;
const MAX_RECEIVED: usize = 256;

/// What a card says on its own.
pub enum Note {
    Frame(Frame),
    ScanDone,
    /// A scan is nearly done.
    ScanRoundDone,
    /// The card stopped to stay on the channel.
    LeftChannel,
    /// So many beacons in a row did not come.
    Missed(u32),
    /// The access point goes to another channel.
    Moves,
    /// The temperature in degrees.
    TooHot(u16),
}

/// What each kind of card does in its own way. An error means that the card
/// has to start again. It continues the sentence "the card ...".
pub trait Card {
    fn address(&self) -> [u8; 6];
    /// Where this card may be used, by its own word.
    fn channels(&self) -> &[u8];
    fn now(&self) -> Duration;
    /// Looks what happened, for [`Self::next_note`].
    fn look(&mut self) -> Result<(), String>;
    fn next_note(&mut self) -> Option<Note>;

    fn has_room(&self) -> bool;
    /// Hands over a frame. There has to be room.
    fn send(&mut self, header: &[u8; HEADER], content: &[u8], way: Way);
    /// Waits until the card is done with all frames, but not longer.
    fn wait_until_sent(&mut self, limit: Duration) -> Result<(), String>;

    /// `name` is a network to call for. `is_joined` lets the card return to its
    /// access point in between.
    fn scan(&mut self, name: &[u8], is_joined: bool) -> Result<(), String>;
    /// Ends a scan, so that it says nothing any more.
    fn end_scan(&mut self) -> Result<(), String>;

    /// Prepares the card for an access point. If the card does not want it, the
    /// answer is false, and the card is as before.
    fn tune(&mut self, connection: &Connection) -> Result<bool, String>;
    /// Stays on the channel long enough to join.
    fn stay(&mut self, station: &Station) -> Result<(), String>;
    /// The access point accepted this PC.
    fn settle(&mut self, connection: &Connection, beat: Beat) -> Result<(), String>;
    /// Tells whether the card can use this key.
    fn add_key(&mut self, key: &RadioKey, station: &Station) -> Result<bool, String>;
    fn remove_key(&mut self, kind: RadioKeyKind, id: u8) -> Result<(), String>;
    /// Undoes everything since [`Self::tune`]. The keys are gone already.
    fn leave(&mut self, connection: &Connection) -> Result<(), String>;

    fn stop(&self);
}

pub struct Radio<C> {
    pub card: C,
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

impl<C: Card> Radio<C> {
    pub fn new(card: C) -> Self {
        Radio {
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
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn next_event(&mut self) -> Option<RadioEvent> {
        self.events.pop_front()
    }

    /// A frame of the network, as Ethernet has it.
    pub fn receive(&mut self) -> Option<Vec<u8>> {
        self.received.pop_front()
    }

    fn now(&self) -> Duration {
        self.card.now()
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
        self.card.scan(name, is_joined)?;
        self.scan = Some(self.now() + SCAN_LIMIT);
        Ok(())
    }

    fn end_scan(&mut self) -> Result<(), String> {
        if self.scan.take().is_some() {
            self.card.end_scan()?;
        }
        Ok(())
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
        if self.card.has_room() {
            let way = Way {
                rate: Some(safe_rate(&connection.station)),
                is_urgent: false,
            };
            self.card.send(header, content, way);
        }
        Ok(())
    }

    fn send_keys(&mut self, content: &[u8]) {
        let Some(connection) = &self.connection else {
            return;
        };
        let (own, access_point) = (self.card.address(), connection.station.address);
        let is_protected = connection.has_key(RadioKeyKind::Pairwise);
        let way = Way {
            rate: Some(safe_rate(&connection.station)),
            is_urgent: true,
        };
        let frame = about_keys(content, own, access_point);
        let frame = pack(&frame, own, access_point, is_protected);
        if let Some((header, content)) = frame.filter(|_| self.card.has_room()) {
            self.card.send(&header, &content, way);
        }
    }

    /// Sends a frame of the network. False if there is no room now.
    pub fn send(&mut self, ethernet: &[u8]) -> bool {
        let connection = self.connection.as_ref();
        let Some(connection) = connection.filter(|it| it.is_settled && self.is_open) else {
            // It is lost, as with a cable that is not plugged in.
            return true;
        };
        if !self.card.has_room() {
            return false;
        }
        let is_protected = connection.has_key(RadioKeyKind::Pairwise);
        let access_point = connection.station.address;
        if let Some((header, content)) =
            pack(ethernet, self.card.address(), access_point, is_protected)
        {
            self.card.send(&header, &content, Way::default());
        }
        true
    }

    /// Does what is due. An error means that the card has to start again.
    pub fn work(&mut self) -> Result<(), String> {
        self.card.look()?;
        while let Some(note) = self.card.next_note() {
            self.handle(note)?;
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

    fn handle(&mut self, note: Note) -> Result<(), String> {
        match note {
            Note::Frame(frame) => self.hear(frame)?,
            Note::ScanDone => {
                if self.scan.take().is_some() {
                    self.tell(RadioEvent::ScanDone);
                }
            }
            Note::ScanRoundDone => {
                let soon = self.now() + LAST_WORD;
                self.scan = self.scan.map(|end| end.min(soon));
            }
            Note::LeftChannel => {
                if let Some(connection) = &mut self.connection {
                    connection.stays = false;
                }
            }
            Note::Missed(count) if count <= MISSING => {}
            Note::Missed(_) | Note::Moves => self.lose(),
            Note::TooHot(degrees) => {
                return Err(alloc::format!("is too hot, it says {degrees} °C"));
            }
        }
        Ok(())
    }

    fn lose(&mut self) {
        if self.connection.as_ref().is_some_and(|it| it.is_settled) {
            self.tell(RadioEvent::Lost);
        }
    }

    fn hear(&mut self, frame: Frame) -> Result<(), String> {
        let own = self.card.address();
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
