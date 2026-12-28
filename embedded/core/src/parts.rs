//! What is on the bus, for whoever asks.

use evolos_device::{
    Found, Health, MAX_PARTS, PICTURE_PART, Part, Picture, Refusal, Reply, Value, Values,
};
use evolos_parts::{Sure, search, ssd1306};
use heapless::Vec;

use crate::{Board, Node};

impl<B: Board> Node<B> {
    /// Reads the sensors and brings the screen up to date. Call it once a second.
    pub fn work(&mut self) {
        let now = self.seconds();
        if let Some(bus) = self.board.bus() {
            self.parts.work(bus, &self.name, now);
        }
    }

    pub(crate) fn search(&mut self) -> Result<Reply, Refusal> {
        let bus = self.board.bus().ok_or(Refusal::NoBus)?;
        let mut all = Found::new();
        for (known, sure) in search(bus) {
            // There is room for every known part.
            let _ = all.push(Part {
                address: known.address,
                name: known.name.try_into().unwrap_or_default(),
                certain: sure == Sure::Certain,
                works: self.parts.works(known.address),
            });
        }
        Ok(Reply::Found(all))
    }

    /// Draws only what was asked for, so it needs no room for all of it.
    pub(crate) fn picture(&self, start: u16) -> Result<Reply, Refusal> {
        let (picture, turn) = self.parts.picture().ok_or(Refusal::NoScreen)?;
        let mut dots = Vec::from_array([0; PICTURE_PART]);
        let count = picture.dots(start.into(), &mut dots);
        dots.truncate(count);
        let (width, height) = ssd1306::SIZE;
        Ok(Reply::Picture(Picture {
            address: ssd1306::ADDRESS,
            width,
            height,
            turn,
            dots,
        }))
    }

    pub(crate) fn health(&self) -> Reply {
        let now = self.seconds();
        let all = self.parts.health().iter().map(|one| Health {
            address: one.known.address,
            name: one.known.name.try_into().unwrap_or_default(),
            works: one.works,
            age: one.measured.map(|then| now.saturating_sub(then)),
            since: now.saturating_sub(one.since),
            losses: one.losses,
        });
        // There is room for every known part.
        Reply::Health(all.take(MAX_PARTS).collect())
    }

    /// Since the start.
    fn seconds(&self) -> u32 {
        (self.board.milliseconds() / 1000) as u32
    }

    pub(crate) fn measured(&self, address: u8) -> Result<Reply, Refusal> {
        let values = self.parts.values(address).ok_or(Refusal::NoSuchPart)?;
        let values = values.iter().map(|value| Value {
            what: value.what.try_into().unwrap_or_default(),
            unit: value.unit.try_into().unwrap_or_default(),
            thousandths: value.thousandths,
        });
        Ok(Reply::Measured(values.collect::<Values>()))
    }
}
