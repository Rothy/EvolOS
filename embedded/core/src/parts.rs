//! What is on the bus, for whoever asks.

use evolos_device::{Found, Part, Refusal, Reply, Value, Values};
use evolos_parts::{Sure, search};

use crate::{Board, Node};

impl<B: Board> Node<B> {
    /// Reads the sensors and brings the screen up to date. Call it once a second.
    pub fn work(&mut self) {
        if let Some(bus) = self.board.bus() {
            self.parts.work(bus, &self.name);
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
