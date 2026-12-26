//! Talks to a paired device over the network.

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

use evolos_device::{
    PORT, Reply, Request,
    frame::{self, Frame, MAX_PACKED},
};
use evolos_secure::{Call, Connection, EXTRA, SECOND};

use crate::known::{self, Device};

const WAIT: Duration = Duration::from_secs(5);
/// The first packet after a pause can get lost.
const ATTEMPTS: usize = 2;

const MAX_SENT: usize = MAX_PACKED + EXTRA;

pub struct Remote {
    stream: TcpStream,
    connection: Connection,
}

impl Remote {
    pub fn open(name: &str) -> Result<Self, String> {
        let device = known::device(name)?;
        let mut problem = format!("\"{name}\" had no address when it was paired.");
        for address in &device.addresses {
            for _ in 0..ATTEMPTS {
                match TcpStream::connect_timeout(&SocketAddr::new(*address, PORT), WAIT) {
                    Ok(stream) => return Self::greet(stream, &device),
                    Err(error) => problem = format!("\"{name}\" at {address}: {error}"),
                }
            }
        }
        Err(problem)
    }

    fn greet(mut stream: TcpStream, device: &Device) -> Result<Self, String> {
        let text = |error: std::io::Error| {
            format!("The device refused the connection. Is this PC still an owner? ({error})")
        };
        let secure = |error| format!("The connection is not secure: {error:?}");
        stream.set_read_timeout(Some(WAIT)).map_err(text)?;
        stream.set_nodelay(true).map_err(text)?;
        let me = known::identity()?;
        let (call, first) = Call::new(&me, &device.key.0, known::random).map_err(secure)?;
        stream.write_all(&first).map_err(text)?;
        let mut second = [0; SECOND];
        stream.read_exact(&mut second).map_err(text)?;
        let connection = call.answered(&second).map_err(secure)?;
        Ok(Self { stream, connection })
    }

    pub fn ask(&mut self, number: u16, request: &Request) -> Result<Option<Frame<Reply>>, String> {
        let text = |error: std::io::Error| format!("The connection is lost: {error}");
        let mut plain = [0; MAX_PACKED];
        let plain = frame::pack(number, request, &mut plain).ok_or("This is too long.")?;
        let mut sent = [0; MAX_SENT];
        let sent = self
            .connection
            .write(plain, &mut sent)
            .map_err(|error| format!("{error:?}"))?;
        let length = (sent.len() as u16).to_be_bytes();
        self.stream
            .write_all(&[&length[..], sent].concat())
            .map_err(text)?;
        let mut length = [0; 2];
        self.stream.read_exact(&mut length).map_err(text)?;
        let mut message = vec![0; usize::from(u16::from_be_bytes(length))];
        self.stream.read_exact(&mut message).map_err(text)?;
        let mut plain = vec![0; message.len()];
        let plain = self
            .connection
            .read(&message, &mut plain)
            .map_err(|_| "The answer was changed on its way.")?;
        Ok(frame::unpack(plain))
    }
}
