//! How much may be on its way to the one that looks. Without a limit, everything would
//! pile up in the network, and the person there would see what was true long ago.

use alloc::collections::VecDeque;
use core::time::Duration;
use evolos_secure::Error;

use crate::{CAME, MAX_RECORD};

/// Bytes that may be unconfirmed. The other side confirms only each [`CAME`], so with
/// less than this and one record more, both would wait for each other.
const LEAST: u32 = 32 << 10;
const MOST: u32 = 64 << 10;
/// Pictures that nobody has seen yet.
const PICTURES: u32 = 2;
/// A confirmation that takes longer halves the limit.
const SLOW: Duration = Duration::from_millis(250);
/// One that comes sooner doubles it.
const FAST: Duration = Duration::from_millis(100);

const _: () = assert!(LEAST as usize >= CAME as usize + 2 + MAX_RECORD);

pub struct Flow {
    limit: u32,
    /// Both go on at 0 after 4 GiB.
    sent: u32,
    came: u32,
    /// Where each part ends that is on its way, and when it left.
    parts: VecDeque<(u32, Duration)>,
    pictures: u32,
    shown: u32,
}

impl Default for Flow {
    fn default() -> Flow {
        Flow {
            limit: MOST,
            sent: 0,
            came: 0,
            parts: VecDeque::new(),
            pictures: 0,
            shown: 0,
        }
    }
}

impl Flow {
    pub fn has_room(&self, bytes: usize) -> bool {
        self.on_its_way() as usize + bytes <= self.limit as usize
    }

    pub fn on_its_way(&self) -> u32 {
        self.sent.wrapping_sub(self.came)
    }

    /// Something has left. `total` is what [`crate::Talk::sent`] says.
    pub fn sent(&mut self, total: u32, now: Duration) {
        if total != self.sent {
            self.sent = total;
            self.parts.push_back((total, now));
        }
    }

    /// Everything up to this byte is there. Fails if it was never sent, or if it was
    /// confirmed before.
    pub fn came(&mut self, total: u32, now: Duration) -> Result<(), Error> {
        let new = total.wrapping_sub(self.came);
        if new > self.on_its_way() {
            return Err(Error::Broken);
        }
        if new == 0 {
            return Ok(());
        }
        // The part with the last confirmed byte says how long it took. What is not
        // confirmed yet can also wait for the next bytes, and says nothing.
        while let Some((end, left)) = self.parts.front().copied() {
            let length = end.wrapping_sub(self.came);
            if length >= new {
                self.measure(now.saturating_sub(left));
            }
            if length > new {
                break;
            }
            self.parts.pop_front();
            if length == new {
                break;
            }
        }
        self.came = total;
        Ok(())
    }

    fn measure(&mut self, took: Duration) {
        if took > SLOW {
            self.limit = (self.limit / 2).max(LEAST);
        } else if took < FAST {
            self.limit = (self.limit * 2).min(MOST);
        }
    }

    /// Whether the next picture may begin. It is better to wait here, because then it is
    /// newer once it leaves.
    pub fn may_begin(&self) -> bool {
        self.pictures.wrapping_sub(self.shown) < PICTURES
    }

    /// The number of the picture that leaves now.
    pub fn next_picture(&mut self) -> u32 {
        self.pictures = self.pictures.wrapping_add(1);
        self.pictures
    }

    /// The number of the last picture that has left. 0: none has.
    pub fn last_picture(&self) -> u32 {
        self.pictures
    }

    /// The person has this picture, and so none of the older ones any more.
    pub fn shown(&mut self, number: u32) -> Result<(), Error> {
        let on_its_way = self.pictures.wrapping_sub(self.shown);
        if number.wrapping_sub(self.shown) > on_its_way {
            return Err(Error::Broken);
        }
        self.shown = number;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: u32 = 2 + MAX_RECORD as u32;

    fn ms(number: u64) -> Duration {
        Duration::from_millis(number)
    }

    /// Sends whole records as long as there is room.
    fn fill(flow: &mut Flow, now: Duration) -> u32 {
        let mut count = 0;
        while flow.has_room(RECORD as usize) {
            flow.sent(flow.sent.wrapping_add(RECORD), now);
            count += 1;
        }
        count
    }

    #[test]
    fn never_more_than_the_limit_is_on_its_way() {
        let mut flow = Flow::default();
        assert_eq!(fill(&mut flow, ms(0)), MOST / RECORD);
        assert!(flow.on_its_way() <= MOST);
        assert_eq!(fill(&mut flow, ms(9000)), 0);
        flow.came(RECORD, ms(9000)).unwrap();
        assert!(flow.on_its_way() <= MOST - RECORD);
    }

    #[test]
    fn a_slow_line_gets_less_and_a_fast_one_more() {
        let mut flow = Flow::default();
        fill(&mut flow, ms(0));
        flow.came(RECORD, ms(251)).unwrap();
        assert_eq!(flow.limit, LEAST);
        flow.came(2 * RECORD, ms(9000)).unwrap();
        assert_eq!(flow.limit, LEAST, "it is never less");
        flow.came(flow.sent, ms(9000)).unwrap();
        fill(&mut flow, ms(9000));
        flow.came(flow.sent, ms(9200)).unwrap();
        assert_eq!(flow.limit, LEAST, "neither slow nor fast");
        fill(&mut flow, ms(9200));
        flow.came(flow.sent, ms(9299)).unwrap();
        assert_eq!(flow.limit, MOST);
    }

    /// The other side confirms the first small part only together with later ones.
    #[test]
    fn a_pause_does_not_make_a_line_slow() {
        let mut flow = Flow::default();
        flow.sent(100, ms(0));
        flow.sent(20_000, ms(60_000));
        flow.came(16_484, ms(60_010)).unwrap();
        assert_eq!(flow.limit, MOST);
        flow.came(20_000, ms(60_400)).unwrap();
        assert_eq!(flow.limit, LEAST, "the rest of it took long");
        assert!(flow.parts.is_empty());
    }

    /// Whoever confirms each [`CAME`] is never waited for in vain.
    #[test]
    fn both_sides_never_wait_for_each_other() {
        for size in [1, 23, 700, 5000, RECORD] {
            let mut flow = Flow {
                limit: LEAST,
                ..Flow::default()
            };
            let mut came = 0;
            for step in 0..2000 {
                assert!(flow.has_room(size as usize), "{size} {step}");
                flow.sent(flow.sent + size, ms(300 * step));
                // Slow each time, so the limit stays small.
                if flow.sent - came >= CAME {
                    came = flow.sent;
                    flow.came(came, ms(300 * step + 299)).unwrap();
                }
            }
        }
    }

    #[test]
    fn it_goes_on_after_four_gibibytes() {
        let start = u32::MAX - 100_000;
        let mut flow = Flow {
            sent: start,
            came: start,
            pictures: u32::MAX - 3,
            shown: u32::MAX - 3,
            ..Flow::default()
        };
        for step in 0..1000 {
            assert!(fill(&mut flow, ms(step)) > 0, "{step}");
            assert!(flow.on_its_way() <= MOST);
            let half = flow.came.wrapping_add(flow.on_its_way() / 2);
            flow.came(half, ms(step + 1)).unwrap();
            flow.came(flow.sent, ms(step + 1)).unwrap();
            assert!(flow.parts.is_empty());
            assert!(flow.may_begin());
            let number = flow.next_picture();
            flow.shown(number).unwrap();
        }
        assert!(flow.sent < start && flow.pictures < 1000);
    }

    #[test]
    fn two_pictures_wait_for_somebody_to_see_them() {
        let mut flow = Flow::default();
        assert!(flow.may_begin());
        assert_eq!((flow.next_picture(), flow.may_begin()), (1, true));
        assert_eq!((flow.next_picture(), flow.may_begin()), (2, false));
        flow.shown(1).unwrap();
        assert_eq!((flow.may_begin(), flow.next_picture()), (true, 3));
        flow.shown(3).unwrap();
        assert_eq!((flow.next_picture(), flow.may_begin()), (4, true));
    }

    #[test]
    fn nobody_confirms_what_was_never_sent() {
        let mut flow = Flow::default();
        assert!(flow.came(1, ms(0)).is_err() && flow.shown(1).is_err());
        flow.sent(500, ms(0));
        flow.next_picture();
        flow.came(300, ms(0)).unwrap();
        flow.shown(1).unwrap();
        for wrong in [299, 501, 0, u32::MAX] {
            assert!(flow.came(wrong, ms(0)).is_err(), "{wrong}");
        }
        for wrong in [0, 2, u32::MAX] {
            assert!(flow.shown(wrong).is_err(), "{wrong}");
        }
        assert_eq!(flow.on_its_way(), 200, "and nothing of it counts");
        assert!(flow.came(300, ms(0)).is_ok() && flow.shown(1).is_ok());
    }
}
