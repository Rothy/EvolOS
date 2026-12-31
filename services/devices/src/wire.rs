//! Asks a device at the cable one question after the other.

use alloc::vec::Vec;

use evolos_device::{
    Reply, Request,
    frame::{self, MAX_FRAME, Receiver},
};
use evolos_protocol::{MAX_SERIAL, SerialRequest};
use zeroize::Zeroizing;

/// The speed of the port, in bits a second.
const SPEED: u32 = 115_200;

pub struct Wire {
    port: u32,
    receiver: Receiver,
    number: u16,
}

impl Wire {
    pub fn new(port: u32) -> Wire {
        Wire {
            port,
            receiver: Receiver::new(),
            number: 0,
        }
    }

    pub fn open(&self) -> SerialRequest {
        let (port, speed) = (self.port, SPEED);
        SerialRequest::Open { port, speed }
    }

    pub fn close(&self) -> SerialRequest {
        SerialRequest::Close { port: self.port }
    }

    /// `None` if it cannot be written.
    pub fn ask(&mut self, request: &Request) -> Option<Vec<SerialRequest>> {
        // An answer that was late does not fit the next question.
        self.number = self.number.wrapping_add(1);
        // There can be a password in it.
        let mut buffer = Zeroizing::new([0; MAX_FRAME]);
        let bytes = frame::write(self.number, request, &mut buffer)?;
        let port = self.port;
        let parts = bytes.chunks(MAX_SERIAL).map(Vec::from);
        let parts = parts.map(|bytes| SerialRequest::Write { port, bytes });
        Some(parts.collect())
    }

    /// The answers to the last question in what arrived. `None` is one that this EvolOS
    /// does not understand.
    pub fn answers(&mut self, arrived: Vec<u8>) -> Vec<Option<Reply>> {
        let mut answers = Vec::new();
        for byte in arrived {
            if let Some(frame) = self.receiver.push::<Reply>(byte)
                && frame.number == self.number
            {
                answers.push(frame.content);
            }
        }
        answers
    }
}
