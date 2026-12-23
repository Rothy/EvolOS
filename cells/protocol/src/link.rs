use alloc::{collections::VecDeque, vec::Vec};
use core::marker::PhantomData;
use evolos_cell::{
    Handle,
    api::{Error, Rights},
    log,
};
use serde::{Serialize, de::DeserializeOwned};

/// Messages that wait here while the queue of the other side is full.
const MAX_WAITING: usize = 256;

/// Messages to take from one link before the others get their turn.
pub const ROUND: usize = 32;

/// One end of a channel that sends `Out` and receives `In`.
pub struct Link<Out, In> {
    channel: Handle,
    waiting: VecDeque<Vec<u8>>,
    messages: PhantomData<fn(Out) -> In>,
}

pub(crate) fn encode<T: Serialize>(message: &T) -> Vec<u8> {
    postcard::to_allocvec(message).expect("messages can always be written")
}

pub(crate) fn decode<T: DeserializeOwned>(data: &[u8]) -> Option<T> {
    match postcard::take_from_bytes(data) {
        Ok((message, [])) => Some(message),
        _ => None,
    }
}

impl<Out: Serialize, In: DeserializeOwned> Link<Out, In> {
    pub fn new(channel: Handle) -> Self {
        Link {
            channel,
            waiting: VecDeque::new(),
            messages: PhantomData,
        }
    }

    /// To wait for the next message.
    pub fn handle(&self) -> &Handle {
        &self.channel
    }

    /// Sends now or, if the other side is slow, with a later [`Link::flush`].
    /// Fails with `Closed` if the other side is gone, and with `Full` if it is
    /// so far behind that this message is lost.
    pub fn send(&mut self, message: &Out) -> Result<(), Error> {
        self.flush()?;
        let data = encode(message);
        if self.waiting.is_empty() {
            match self.channel.send(&data, None) {
                Err(Error::Full) => {}
                result => return result,
            }
        }
        if self.waiting.len() >= MAX_WAITING {
            return Err(Error::Full);
        }
        self.waiting.push_back(data);
        Ok(())
    }

    /// Sends a message together with a handle, or fails and closes the handle.
    /// The other side gets the given rights at most.
    pub fn give(&mut self, message: &Out, handle: Handle, rights: Rights) -> Result<(), Error> {
        self.flush()?;
        if self.is_behind() {
            return Err(Error::Full);
        }
        self.channel.send(&encode(message), Some((handle, rights)))
    }

    pub fn flush(&mut self) -> Result<(), Error> {
        while let Some(data) = self.waiting.front() {
            match self.channel.send(data, None) {
                Err(Error::Full) => break,
                result => result?,
            }
            self.waiting.pop_front();
        }
        Ok(())
    }

    /// True while messages wait on this side.
    pub fn is_behind(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The next message, or `None` if there is none yet or it makes no sense.
    /// To stay fair, read at most [`ROUND`] before looking at other links.
    pub fn receive(&mut self) -> Result<Option<(In, Option<Handle>)>, Error> {
        let Some((data, handle)) = self.channel.receive()? else {
            return Ok(None);
        };
        let message = decode(&data);
        if message.is_none() {
            log!("ignored a message of {} bytes", data.len());
        }
        Ok(message.map(|message| (message, handle)))
    }
}
