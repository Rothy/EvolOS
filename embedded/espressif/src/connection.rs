//! Answers the owners of the device over the network, and other devices that may
//! use something here. Also calls other devices.

use core::cell::{Cell, RefCell};

use embassy_futures::select::{Either, select};
use embassy_net::{IpEndpoint, Stack, tcp::TcpSocket};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use esp_hal::rng::Trng;
use evolos_device::{
    PORT, PublicKey, Reply,
    frame::{self, Frame, MAX_PACKED},
};
use evolos_embedded::{Asker, Node, Order};
use evolos_secure::{Call, Connection, EXTRA, FIRST, SECOND, accept};
use serde::{Serialize, de::DeserializeOwned};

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

/// Until another device is reached at one of its addresses. The network repeats
/// a lost message after one second, and then after two more. Starting again is
/// faster than waiting for the second time.
const CONNECT: Duration = Duration::from_millis(1500);
/// From there to its answer.
const ANSWER: Duration = Duration::from_secs(3);
/// How often to look whether there is something to say.
const LOOK: Duration = Duration::from_millis(20);

const MAX_SENT: usize = MAX_PACKED + EXTRA;

/// How many connections there can be at the same time. An EvolOS stays connected
/// all the time, and there can be several of them.
pub const PLACES: usize = 4;
/// So long all places may be taken before a quiet connection has to end. A
/// device that only switches something is gone sooner.
const CROWDED: Duration = Duration::from_millis(1500);

/// The places for connections that nobody uses now.
pub struct Free(Cell<usize>);

impl Free {
    pub const fn new() -> Self {
        Self(Cell::new(PLACES))
    }

    fn take(&self) -> Taken<'_> {
        self.0.set(self.0.get() - 1);
        Taken(self)
    }

    /// Returns when all places were taken for a while.
    async fn crowded(&self) {
        let mut since = Instant::now();
        while since.elapsed() < CROWDED {
            Timer::after(LOOK).await;
            if self.0.get() > 0 {
                since = Instant::now();
            }
        }
    }
}

struct Taken<'a>(&'a Free);

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        self.0.0.set(self.0.0.get() + 1);
    }
}

/// One place for a connection. There can be several at the same time.
pub async fn serve(stack: Stack<'_>, node: &RefCell<Node<Chip>>, free: &Free) -> ! {
    let mut receive = [0; 1024];
    let mut send = [0; 1024];
    loop {
        let mut socket = TcpSocket::new(stack, &mut receive, &mut send);
        let accepted = socket.accept(PORT).await.is_ok();
        let talked = accepted && talk(&mut socket, node, free).await.is_some();
        socket.close();
        let _ = with_timeout(SEND, socket.flush()).await;
        socket.abort();
        if !talked {
            Timer::after(PAUSE).await;
        }
    }
}

/// Tells other devices what this one wants from them, one after the other.
pub async fn call(stack: Stack<'_>, node: &RefCell<Node<Chip>>) -> ! {
    let mut receive = [0; 1024];
    let mut send = [0; 1024];
    loop {
        let order = node.borrow().order();
        let Some(order) = order.filter(|_| stack.is_link_up()) else {
            Timer::after(LOOK).await;
            continue;
        };
        let mut reply = None;
        for &place in &order.places {
            let mut socket = TcpSocket::new(stack, &mut receive, &mut send);
            let there = IpEndpoint::from((place, PORT));
            let connected = with_timeout(CONNECT, socket.connect(there)).await;
            if matches!(connected, Ok(Ok(()))) {
                let answer = with_timeout(ANSWER, ask(&mut socket, node, &order)).await;
                reply = answer.ok().flatten();
            }
            // The other device has only few places for connections.
            socket.close();
            let _ = with_timeout(PAUSE, socket.flush()).await;
            socket.abort();
            if reply.is_some() {
                break;
            }
        }
        node.borrow_mut().answered(&order, reply.as_ref());
    }
}

async fn ask(
    socket: &mut TcpSocket<'_>,
    node: &RefCell<Node<Chip>>,
    order: &Order,
) -> Option<Reply> {
    let (call, first) = Call::new(node.borrow().identity()?, &order.key.0, random).ok()?;
    write(socket, &first).await?;
    let mut second = [0; SECOND];
    read(socket, &mut second).await?;
    // Only the device with this key can answer in the right way.
    let mut connection = call.answered(&second).ok()?;
    post(socket, &mut connection, 1, &order.request).await?;
    receive::<Reply>(socket, &mut connection).await?.content
}

/// Real random numbers, or `false` while the radio is off.
pub fn random(bytes: &mut [u8]) -> bool {
    Trng::try_new().map(|source| source.read(bytes)).is_ok()
}

/// Returns `None` if nobody proved to be somebody known here.
async fn talk(socket: &mut TcpSocket<'_>, node: &RefCell<Node<Chip>>, free: &Free) -> Option<()> {
    // Given back as soon as this ends, so that only one of several has to go.
    let _taken = free.take();
    let start = async {
        let mut first = [0; FIRST];
        read(socket, &mut first).await?;
        let (mut connection, key, second) = {
            let node = node.borrow();
            let knows = |key: &_| node.knows(&PublicKey(*key));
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
        if !node.borrow().knows(&key) {
            break;
        }
        let reply = node.borrow_mut().answer(Asker::Owner(key), &request);
        let sending = post(socket, &mut connection, request.number, &reply);
        if with_timeout(SEND, sending).await.ok().flatten().is_none() {
            break;
        }
        let waiting = receive(socket, &mut connection);
        next = match select(with_timeout(IDLE, waiting), free.crowded()).await {
            Either::First(request) => request.ok().flatten(),
            Either::Second(()) => None,
        };
    }
    Some(())
}

async fn post(
    socket: &mut TcpSocket<'_>,
    connection: &mut Connection,
    number: u16,
    content: &impl Serialize,
) -> Option<()> {
    let mut plain = [0; MAX_PACKED];
    let mut sent = [0; 2 + MAX_SENT];
    let plain = frame::pack(number, content, &mut plain)?;
    let length = connection.write(plain, &mut sent[2..]).ok()?.len();
    sent[..2].copy_from_slice(&(length as u16).to_be_bytes());
    write(socket, &sent[..2 + length]).await
}

/// `None` ends the connection, also after a message that was changed.
async fn receive<T: DeserializeOwned>(
    socket: &mut TcpSocket<'_>,
    connection: &mut Connection,
) -> Option<Frame<T>> {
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
