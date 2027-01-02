//! What Automation sees of a device, and what becomes of its wishes there.

use alloc::{string::String, vec::Vec};
use evolos_device::{Function, Kind, Rights};
pub use evolos_protocol::owner;
use evolos_protocol::{DeviceProblem, DeviceThing, Said, Tag, ThingId, ThingKind};

use super::{Asker, Device, Known, Wish};
use crate::desk::{NOBODY, is_of_another};

/// A person sorts by this group of tags.
const ROOM: &str = "Room";

/// What a person looks at before they agree to a wish. If any of it changes, they
/// were asked about something else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Basis {
    rights: Rights,
    function: Function,
    said: Said,
}

impl Device {
    /// One for each function in their order. A bus is none, because it is neither
    /// on nor off. A passive manager only has a copy, so it knows no states.
    pub fn things(&self, is_active: bool) -> Vec<DeviceThing> {
        let room = self.room();
        // If the functions are others now, nobody reads these any more.
        let knows_states =
            is_active && self.is_connected && self.rights.observe && self.changed.is_none();
        // It can have a rule of which Automation has to hear first.
        let may_read = self.rights.observe && self.changed.is_none();
        let waits_for = |known: &Known| {
            let is_output = matches!(known.function.kind, Kind::Output { .. });
            is_output && may_read && !known.was_asked
        };
        let can_switch = is_active && self.rights.control && self.changed.is_none();
        let things = self.known.iter().filter_map(|known| {
            let kind = thing_kind(&known.function.kind)?;
            let last = known.last.filter(|_| knows_states && !waits_for(known));
            Some(DeviceThing {
                id: ThingId {
                    owner: self.owner,
                    name: known.function.name.as_str().into(),
                },
                kind,
                about: known.said.about.clone(),
                harm: known.said.harm,
                device: self.name.clone(),
                room: room.clone(),
                on: last.map(|(on, _)| on),
                measured: last.map(|(_, at)| at).filter(|_| known.on.is_none()),
                is_reached: is_active && self.is_connected && !waits_for(known),
                may_switch: can_switch && kind == ThingKind::Output,
            })
        });
        things.collect()
    }

    pub(super) fn room(&self) -> Option<String> {
        let mut tags = self.tags.iter();
        tags.find(|tag| is_room(tag)).map(|tag| tag.value.clone())
    }

    pub fn has_thing(&self, name: &str) -> bool {
        let mut all = self.known.iter().map(|known| &known.function);
        all.any(|one| one.name.as_str() == name && thing_kind(&one.kind).is_some())
    }

    /// Fails if the rules forbid to switch it, even if a person agrees.
    pub fn basis(&self, function: &str) -> Result<Basis, DeviceProblem> {
        self.check(&Wish::Switch {
            function: function.into(),
            on: false,
            agreed: true,
        })?;
        let known = self.find(function)?;
        Ok(Basis {
            rights: self.rights,
            function: known.function.clone(),
            said: known.said.clone(),
        })
    }

    /// Whether the wish of Automation with this number has no answer yet.
    pub fn has_wish(&self, number: u32) -> bool {
        let mut jobs = self.jobs.iter();
        jobs.any(|job| job.id == Some(Asker::Control(number)))
    }

    /// What the chat here still wants is done, but nobody hears of it. See [`NOBODY`].
    pub fn chat_lost(&mut self) {
        for job in &mut self.jobs {
            if let Some(Asker::Chat(id)) = &mut job.id
                && !is_of_another(*id)
            {
                *id = NOBODY;
            }
        }
    }

    /// Whoever had the wishes with these numbers is gone. What the device got already
    /// still happens, the rest does not.
    pub fn end_wishes(&mut self, is_ended: impl Fn(u32) -> bool) {
        let mut is_first = self.sent.is_some();
        let is_look = self.sent.as_ref().is_some_and(|sent| sent.is_look);
        self.jobs.retain_mut(|job| {
            let is_sent = core::mem::take(&mut is_first);
            if !matches!(job.id, Some(Asker::Control(number)) if is_ended(number)) {
                return true;
            }
            // The answer on its way still needs a place.
            job.id = None;
            if is_look {
                job.wish = Wish::Look;
            }
            is_sent
        });
    }
}

fn thing_kind(kind: &Kind) -> Option<ThingKind> {
    match kind {
        Kind::Output { .. } => Some(ThingKind::Output),
        Kind::Input { .. } => Some(ThingKind::Contact),
        Kind::Bus { .. } => None,
    }
}

fn is_room(tag: &Tag) -> bool {
    let group = tag.group.as_ref();
    group.is_some_and(|group| group.eq_ignore_ascii_case(ROOM))
}
