//! A device calls another one, as `call` in the firmware does it: only if a rule
//! wants something there, and only the one with the right key can answer.

use std::net::IpAddr;

use evolos_device::{
    Reply,
    frame::{self, Frame, MAX_PACKED},
};
use evolos_embedded::Order;
use evolos_secure::{Call, Connection, EXTRA, SECOND};

use crate::{FakeDevice, random};

enum Step {
    Called(Box<Call>),
    Asked(Connection),
}

pub struct Calling {
    order: Order,
    step: Step,
}

impl FakeDevice {
    /// Where to look for the other device, and what to send there first. `None`
    /// if this one wants nothing now.
    pub fn call(&mut self) -> Option<(Vec<IpAddr>, Vec<u8>)> {
        let order = self.node.order()?;
        let (call, first) = Call::new(self.node.identity()?, &order.key.0, random).ok()?;
        let places = order.places.iter().copied().collect();
        let step = Step::Called(call.into());
        self.calling = Some(Calling { order, step });
        Some((places, first.into()))
    }

    /// The other device sent this, or nothing. Returns what to send next, or
    /// `None` once the call is over.
    pub fn hear(&mut self, data: Option<&[u8]>) -> Option<Vec<u8>> {
        let Calling { order, step } = self.calling.take()?;
        let reply = match step {
            Step::Called(call) => {
                if let Some((step, question)) = data.and_then(|data| ask(*call, data, &order)) {
                    self.calling = Some(Calling { order, step });
                    return Some(question);
                }
                None
            }
            Step::Asked(connection) => data.and_then(|data| read(connection, data)),
        };
        self.node.answered(&order, reply.as_ref());
        None
    }
}

fn ask(call: Call, second: &[u8], order: &Order) -> Option<(Step, Vec<u8>)> {
    let second: &[u8; SECOND] = second.try_into().ok()?;
    let mut connection = call.answered(second).ok()?;
    let (mut plain, mut sent) = ([0; MAX_PACKED], [0; MAX_PACKED + EXTRA]);
    let plain = frame::pack(1, &order.request, &mut plain)?;
    let message = connection.write(plain, &mut sent).ok()?;
    let mut question = Vec::from((message.len() as u16).to_be_bytes());
    question.extend_from_slice(message);
    Some((Step::Asked(connection), question))
}

fn read(mut connection: Connection, data: &[u8]) -> Option<Reply> {
    let mut plain = [0; MAX_PACKED + EXTRA];
    let answer = connection.read(data.get(2..)?, &mut plain).ok()?;
    let answer: Frame<Reply> = frame::unpack(answer)?;
    answer.content
}
