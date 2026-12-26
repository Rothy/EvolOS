//! Answers the owners of the device over the network.

use core::cell::RefCell;

use embassy_net::{Stack, tcp::TcpSocket};
use embassy_time::{Duration, Timer, with_timeout};
use esp_hal::rng::Trng;
use evolos_device::{
    PORT, PublicKey, Request,
    frame::{self, Frame, MAX_PACKED},
};
use evolos_embedded::{Asker, Node};
use evolos_secure::{Connection, EXTRA, FIRST, accept};

use crate::board::Chip;

/// From the first byte to the first request. A stranger can record the first
/// message and send it again, but never a request that fits, so this is also
/// the longest time a stranger can keep a place.
const START: Duration = Duration::from_secs(5);
/// Between two requests.
const IDLE: Duration = Duration::from_secs(30);
const SEND: Duration = Duration::from_secs(5);
/// Checking who calls keeps the chip busy for a moment. After somebody wrong,
/// the pause leaves time for everything else.
const PAUSE: Duration = Duration::from_secs(1);

const MAX_SENT: usize = MAX_PACKED + EXTRA;

/// One place for a connection. There can be several at the same time.
pub async fn serve(stack: Stack<'_>, node: &RefCell<Node<Chip>>) -> ! {
    let mut receive = [0; 1024];
    let mut send = [0; 1024];
    loop {
        let mut socket = TcpSocket::new(stack, &mut receive, &mut send);
        let accepted = socket.accept(PORT).await.is_ok();
        let talked = accepted && talk(&mut socket, node).await.is_some();
        socket.close();
        let _ = with_timeout(SEND, socket.flush()).await;
        socket.abort();
        if !talked {
            Timer::after(PAUSE).await;
        }
    }
}

/// Real random numbers, or `false` while the radio is off.
pub fn random(bytes: &mut [u8]) -> bool {
    Trng::try_new().map(|source| source.read(bytes)).is_ok()
}

/// Returns `None` if nobody proved to be an owner.
async fn talk(socket: &mut TcpSocket<'_>, node: &RefCell<Node<Chip>>) -> Option<()> {
    let start = async {
        let mut first = [0; FIRST];
        read(socket, &mut first).await?;
        let (mut connection, key, second) = {
            let node = node.borrow();
            let knows = |key: &_| node.rights(&PublicKey(*key)).is_some();
            accept(node.identity()?, &first, random, knows).ok()?
        };
        write(socket, &second).await?;
        let request = receive(socket, &mut connection).await?;
        Some((connection, PublicKey(key), request))
    };
    let (mut connection, key, request) = with_timeout(START, start).await.ok()??;
    let mut next = Some(request);
    while let Some(request) = next {
        // Somebody can be removed while still connected.
        if node.borrow().rights(&key).is_none() {
            break;
        }
        let reply = node.borrow_mut().answer(Asker::Owner(key), &request);
        let mut plain = [0; MAX_PACKED];
        let mut sent = [0; 2 + MAX_SENT];
        let Some(plain) = frame::pack(request.number, &reply, &mut plain) else {
            break;
        };
        let Ok(message) = connection.write(plain, &mut sent[2..]) else {
            break;
        };
        let length = message.len();
        sent[..2].copy_from_slice(&(length as u16).to_be_bytes());
        let sending = write(socket, &sent[..2 + length]);
        if with_timeout(SEND, sending).await.ok().flatten().is_none() {
            break;
        }
        let waiting = receive(socket, &mut connection);
        next = with_timeout(IDLE, waiting).await.ok().flatten();
    }
    Some(())
}

/// `None` ends the connection, also after a message that was changed.
async fn receive(
    socket: &mut TcpSocket<'_>,
    connection: &mut Connection,
) -> Option<Frame<Request>> {
    let mut length = [0; 2];
    read(socket, &mut length).await?;
    let mut message = [0; MAX_SENT];
    let message = message.get_mut(..usize::from(u16::from_be_bytes(length)))?;
    read(socket, message).await?;
    let mut plain = [0; MAX_SENT];
    frame::unpack(connection.read(message, &mut plain).ok()?)
}

async fn read(socket: &mut TcpSocket<'_>, mut data: &mut [u8]) -> Option<()> {
    while !data.is_empty() {
        match socket.read(data).await {
            Ok(count @ 1..) => data = &mut data[count..],
            _ => return None,
        }
    }
    Some(())
}

async fn write(socket: &mut TcpSocket<'_>, mut data: &[u8]) -> Option<()> {
    while !data.is_empty() {
        match socket.write(data).await {
            Ok(count @ 1..) => data = &data[count..],
            _ => return None,
        }
    }
    Some(())
}
