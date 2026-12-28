//! Sends a new firmware to one device. The device itself decides whether it
//! takes it: docs/adr/0028-updates-for-devices.md

use evolos_device::{LastUpdate, Offer, PART};
use evolos_protocol::UpdateWait;

use super::*;

/// The device reads all of it again before it installs it.
const INSTALLING: Duration = Duration::from_secs(20);
/// Without any progress in between.
const TRIES: u32 = 8;

/// A signed firmware, complete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// The same firmware with the signatures of different publishers. The first
    /// one that the device trusts counts.
    pub offers: Vec<Offer>,
    pub content: Vec<u8>,
}

pub(super) struct Sending {
    image: Rc<Image>,
    /// Which of its offers the device gets.
    offer: usize,
    /// How much of it the device has.
    next: u32,
    tries: u32,
}

/// What a device says about the firmware that it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Runs<'a> {
    pub version: &'a str,
    pub last: LastUpdate,
    pub uptime_seconds: u32,
}

pub(super) fn patience(wish: &Wish) -> Duration {
    match wish {
        Wish::Install => INSTALLING,
        _ => PATIENCE,
    }
}

impl Wish {
    pub(super) fn is_update(&self) -> bool {
        matches!(self, Wish::Offer(..) | Wish::Part(..) | Wish::Install)
    }
}

impl Device {
    /// Its kind of chip, empty until it said it.
    pub fn chip(&self) -> &str {
        &self.chip
    }

    /// `None` until it was asked since EvolOS runs.
    pub fn runs(&self) -> Option<Runs<'_>> {
        self.about.as_ref().map(|about| Runs {
            version: &self.firmware,
            last: about.update,
            uptime_seconds: about.uptime_seconds,
        })
    }

    pub fn is_connected(&self) -> bool {
        self.is_connected
    }

    /// Whether it gets new firmware or starts with it.
    pub fn is_updating(&self) -> bool {
        self.sending.is_some() || self.is_awaited
    }

    /// What has to happen before nothing would go out because of a restart.
    pub fn waits_until_off(&self) -> Option<UpdateWait> {
        let is_output = |known: &&Known| matches!(known.function.kind, Kind::Output { .. });
        let mut outputs = self.known.iter().filter(is_output);
        if !self.has_looked {
            Some(UpdateWait::Reached)
        } else if self.changed.is_some() || !self.rights.observe && !self.known.is_empty() {
            Some(UpdateWait::Unseen)
        } else {
            let is_off = outputs.all(|output| output.on == Some(false));
            (!is_off).then_some(UpdateWait::SwitchedOff)
        }
    }

    pub fn send_firmware(&mut self, image: Rc<Image>, now: Duration) -> Outcome {
        self.sending = Some(Sending {
            image,
            offer: 0,
            next: 0,
            tries: 0,
        });
        self.sent_firmware = None;
        let mut outcome = Outcome::default();
        self.go_on(&mut outcome, now);
        outcome
    }

    /// The device forgets what it has once it starts again.
    pub fn stop_sending(&mut self) {
        self.sending = None;
        self.sent_firmware = None;
        let first = usize::from(self.sent.is_some());
        let mut place = 0;
        self.jobs.retain(|job| {
            place += 1;
            place <= first || !job.wish.is_update()
        });
    }

    /// What became of it: installed, or why not.
    pub fn take_sent_firmware(&mut self) -> Option<Result<(), DeviceProblem>> {
        self.sent_firmware.take()
    }

    /// How much of the firmware the device has.
    pub fn sent_bytes(&self) -> u32 {
        self.sending.as_ref().map_or(0, |sending| sending.next)
    }

    /// The same in percent.
    pub fn sent_percent(&self) -> Option<u8> {
        let sending = self.sending.as_ref()?;
        let whole = u64::from(sending.image.content.len() as u32).max(1);
        Some((u64::from(sending.next) * 100 / whole) as u8)
    }

    /// Asks what it runs now, unless it has something to do.
    pub fn ask_about(&mut self, now: Duration) -> Outcome {
        let mut outcome = Outcome::default();
        if self.has_line && self.is_idle() {
            self.add(None, Wish::About, now);
            self.go_on(&mut outcome, now);
        }
        outcome
    }

    /// What it said before counts no more.
    pub fn expect_restart(&mut self) {
        self.about = None;
        self.is_awaited = true;
    }

    pub(super) fn end_sending(&mut self, result: Result<(), DeviceProblem>) {
        if self.sending.take().is_some() {
            self.sent_firmware = Some(result);
        }
    }

    /// Begins, or goes on after a break. The device says where.
    pub(super) fn send_on(&mut self, now: Duration) {
        let is_going_on = self.jobs.iter().any(|job| job.wish.is_update());
        let Some(sending) = &mut self.sending else {
            return;
        };
        if !self.has_line || is_going_on {
            return;
        }
        if !self.rights.develop {
            return self.end_sending(Err(DeviceProblem::Missing(Right::Develop)));
        }
        sending.tries += 1;
        if sending.tries > TRIES {
            return self.end_sending(Err(DeviceProblem::Unreachable));
        }
        let offer = Wish::Offer(sending.image.clone(), sending.offer);
        self.add(None, offer, now);
    }

    /// The device answered to a part of the update.
    pub(super) fn took(&mut self, asked: &Wish, reply: Reply, now: Duration) {
        let Some(sending) = &mut self.sending else {
            return;
        };
        match (asked, reply) {
            (Wish::Offer(..) | Wish::Part(..), Reply::Next(next)) => {
                let length = sending.image.content.len() as u32;
                if next > sending.next && next <= length {
                    sending.tries = 0;
                } else if matches!(asked, Wish::Part(..)) {
                    // Nothing new arrived there, so it is a try like another.
                    sending.next = next.min(length);
                    return;
                }
                sending.next = next.min(length);
                let wish = if sending.next == length {
                    Wish::Install
                } else {
                    Wish::Part(sending.image.clone(), sending.next)
                };
                self.add(None, wish, now);
            }
            (Wish::Install, Reply::Installing) => self.end_sending(Ok(())),
            (Wish::Offer(..), Reply::Refused(Refusal::Signature))
                if sending.offer + 1 < sending.image.offers.len() =>
            {
                // The next offer follows.
                sending.offer += 1;
                sending.tries = 0;
            }
            // It started again and forgot the beginning, or somebody else took
            // over. Both are asked again with the next offer.
            (_, Reply::Refused(Refusal::NoUpdate)) => {}
            (_, Reply::Refused(Refusal::NotLeading { .. })) => {
                self.claims = self.lead.is_some();
            }
            (_, Reply::Refused(refusal)) => {
                self.end_sending(Err(DeviceProblem::Refused(refusal)));
            }
            _ => self.end_sending(Err(DeviceProblem::Nonsense)),
        }
    }
}

/// The part of the firmware that starts here.
pub(super) fn part(image: &Image, start: u32) -> Request {
    let rest = image.content.get(start as usize..).unwrap_or_default();
    Request::Part {
        start,
        data: rest.iter().copied().take(PART).collect(),
    }
}
