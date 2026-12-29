//! Network frames travel in messages. A frame can be larger than one message, so
//! it is split and joined again.

use crate::{FramePart, MAX_FRAME};
use alloc::vec::Vec;

/// Bytes of a frame in one message. Two messages hold every frame.
const MAX_PART: usize = 800;

pub fn split_frame(frame: &[u8]) -> impl Iterator<Item = FramePart> {
    let count = frame.len().div_ceil(MAX_PART);
    frame
        .chunks(MAX_PART)
        .enumerate()
        .map(move |(index, data)| FramePart {
            first: index == 0,
            last: index + 1 == count,
            data: data.into(),
        })
}

/// Joins the parts. A frame with a missing part or with too many bytes is lost.
#[derive(Default)]
pub struct FrameJoin(Option<Vec<u8>>);

impl FrameJoin {
    pub fn add(&mut self, part: FramePart) -> Option<Vec<u8>> {
        let begun = self.0.take();
        let mut frame = if part.first { Vec::new() } else { begun? };
        if frame.len() + part.data.len() > MAX_FRAME {
            return None;
        }
        frame.extend(part.data);
        if part.last {
            return Some(frame);
        }
        self.0 = Some(frame);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FrameEvent, link};
    use evolos_cell::api::MAX_MESSAGE;

    #[test]
    fn frames_survive_the_way() {
        let mut join = FrameJoin::default();
        for length in [1, 60, MAX_PART, MAX_PART + 1, MAX_FRAME] {
            let frame: Vec<u8> = (0..length).map(|index| index as u8).collect();
            let parts: Vec<FramePart> = split_frame(&frame).collect();
            assert!(parts.len() <= 2);
            let mut result = None;
            for part in parts {
                assert_eq!(result, None);
                let message = link::encode(&FrameEvent::Frame {
                    card: u8::MAX,
                    part: part.clone(),
                });
                assert!(message.len() <= MAX_MESSAGE);
                result = join.add(part);
            }
            assert_eq!(result, Some(frame));
        }
        assert_eq!(split_frame(&[]).count(), 0);
    }

    #[test]
    fn incomplete_frames_are_dropped() {
        let part = |first, last, length| FramePart {
            first,
            last,
            data: vec![7; length],
        };
        let mut join = FrameJoin::default();
        assert_eq!(join.add(part(false, true, 5)), None, "no start");
        assert_eq!(join.add(part(true, false, 5)), None);
        let next = join.add(part(true, true, 3));
        assert_eq!(next.map(|frame| frame.len()), Some(3), "the first is lost");
        assert_eq!(join.add(part(false, true, 5)), None);
        assert_eq!(join.add(part(true, false, MAX_FRAME)), None);
        assert_eq!(join.add(part(false, false, 1)), None, "too long");
        assert_eq!(join.add(part(false, true, 1)), None);
    }
}
