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

/// The same for a link on which a photo leaves at once.
const MAX_WAITING_LONG: usize = 1024;

/// How many of them may hold a handle, because a cell has only a few.
const MAX_WAITING_HANDLES: usize = 32;

/// Messages to take from one link before the others get their turn.
pub const ROUND: usize = 32;

/// One end of a channel that sends `Out` and receives `In`.
pub struct Link<Out, In> {
    channel: Handle,
    waiting: Waiting<(Handle, Rights)>,
    most: usize,
    messages: PhantomData<fn(Out) -> In>,
}

/// Messages in their order, some with a handle.
struct Waiting<H>(VecDeque<(Vec<u8>, Option<H>)>);

impl<H> Waiting<H> {
    /// `send` takes the handle only if it works.
    fn send(
        &mut self,
        data: Vec<u8>,
        mut handle: Option<H>,
        most: usize,
        mut send: impl FnMut(&[u8], &mut Option<H>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.flush(&mut send)?;
        if self.0.is_empty() {
            match send(&data, &mut handle) {
                Err(Error::Full) => {}
                result => return result,
            }
        }
        let handles = self.0.iter().filter(|(_, handle)| handle.is_some()).count();
        if self.0.len() >= most || handle.is_some() && handles >= MAX_WAITING_HANDLES {
            return Err(Error::Full);
        }
        self.0.push_back((data, handle));
        Ok(())
    }

    fn flush(
        &mut self,
        mut send: impl FnMut(&[u8], &mut Option<H>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        while let Some((data, handle)) = self.0.front_mut() {
            match send(data, handle) {
                Err(Error::Full) => break,
                result => result?,
            }
            self.0.pop_front();
        }
        Ok(())
    }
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
            waiting: Waiting(VecDeque::new()),
            most: MAX_WAITING,
            messages: PhantomData,
        }
    }

    /// Like [`Link::new`], but more messages may wait here.
    pub fn new_long(channel: Handle) -> Self {
        Link {
            most: MAX_WAITING_LONG,
            ..Link::new(channel)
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
        self.send_with(message, None)
    }

    /// Like [`Link::send`], but together with a handle, which closes if this
    /// fails. The other side gets the given rights at most.
    pub fn give(&mut self, message: &Out, handle: Handle, rights: Rights) -> Result<(), Error> {
        self.send_with(message, Some((handle, rights)))
    }

    fn send_with(&mut self, message: &Out, handle: Option<(Handle, Rights)>) -> Result<(), Error> {
        let channel = &self.channel;
        let send = |data: &[u8], handle: &mut _| channel.offer(data, handle);
        self.waiting.send(encode(message), handle, self.most, send)
    }

    pub fn flush(&mut self) -> Result<(), Error> {
        let channel = &self.channel;
        self.waiting
            .flush(|data, handle| channel.offer(data, handle))
    }

    /// True while messages wait on this side.
    pub fn is_behind(&self) -> bool {
        !self.waiting.0.is_empty()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;

    /// A channel with little room.
    struct Channel {
        room: usize,
        arrived: Vec<(u8, Option<u32>)>,
    }

    impl Channel {
        fn take(&mut self, data: &[u8], handle: &mut Option<u32>) -> Result<(), Error> {
            if self.room == 0 {
                return Err(Error::Full);
            }
            self.room -= 1;
            self.arrived.push((data[0], handle.take()));
            Ok(())
        }
    }

    #[test]
    fn handles_wait_in_their_order_for_a_slow_cell() {
        let (room, arrived) = (1, Vec::new());
        let mut channel = Channel { room, arrived };
        let mut waiting = Waiting(VecDeque::new());
        let all = [
            (1, None),
            (2, None),
            (3, Some(30)),
            (4, None),
            (5, Some(50)),
        ];
        for (data, handle) in all {
            let sent = waiting.send(vec![data], handle, MAX_WAITING, |data, handle| {
                channel.take(data, handle)
            });
            assert_eq!(sent, Ok(()));
        }
        assert_eq!(channel.arrived, all[..1]);
        for end in [3, 5, 5] {
            channel.room = 2;
            let flushed = waiting.flush(|data, handle| channel.take(data, handle));
            assert_eq!(flushed, Ok(()));
            assert_eq!(channel.arrived, all[..end]);
        }
        assert!(waiting.0.is_empty());
    }

    #[test]
    fn a_cell_that_never_reads_is_noticed() {
        for (handle, most) in [(None, MAX_WAITING), (Some(1), MAX_WAITING_HANDLES)] {
            let mut waiting = Waiting(VecDeque::new());
            let mut send = || waiting.send(vec![0], handle, MAX_WAITING, |_, _| Err(Error::Full));
            assert!((0..most).all(|_| send() == Ok(())));
            assert_eq!(send(), Err(Error::Full));
        }
    }

    #[test]
    fn a_closed_channel_is_no_slow_one() {
        let mut waiting = Waiting(VecDeque::new());
        let sent = waiting.send(vec![0], Some(1), MAX_WAITING, |_, _| Err(Error::Closed));
        assert_eq!(sent, Err(Error::Closed));
        assert!(waiting.0.is_empty());
    }
}
