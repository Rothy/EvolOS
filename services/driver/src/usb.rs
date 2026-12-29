//! What a program can do with its USB device. The driver of the controller
//! checks every request again, because it is the one that knows the device.

use alloc::{collections::VecDeque, format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    MAX_TRANSFER, MAX_USB, UsbEndpoint, UsbEvent, UsbKind, UsbProblem, UsbRequest,
};
use evolos_script::Value;

use crate::calls::{Given, State};

/// The highest bit of an address and of the kind of a control transfer.
const FROM_DEVICE: u8 = 0x80;
/// How long a device may take for what it gets.
const WRITE: Duration = Duration::from_millis(500);

pub type Answer = Result<Vec<u8>, UsbProblem>;

#[derive(Default)]
pub struct Usb {
    endpoints: Vec<UsbEndpoint>,
    /// Endpoints that owe an answer.
    open: Vec<u8>,
    arrived: Vec<(u8, Answer)>,
    /// Answers that are not complete yet.
    parts: Vec<(u8, Vec<u8>)>,
    /// The endpoint that sends without an end.
    streaming: Option<u8>,
    /// What came from there: the part of the memory and the lengths in it.
    packets: VecDeque<(u8, Vec<u16>)>,
    has_broken: bool,
}

impl Usb {
    pub fn new(endpoints: Vec<UsbEndpoint>) -> Self {
        Usb {
            endpoints,
            ..Usb::default()
        }
    }

    pub fn arrive(&mut self, event: UsbEvent) {
        let (endpoint, answer) = match event {
            UsbEvent::Device { .. } => return,
            UsbEvent::Packets { part, lengths, .. } => {
                return self.packets.push_back((part, lengths));
            }
            UsbEvent::Failed { endpoint, .. } if self.streaming == Some(endpoint) => {
                self.end_stream();
                self.has_broken = true;
                return;
            }
            UsbEvent::Stream { endpoint } => (endpoint, Ok(Vec::new())),
            UsbEvent::Part { endpoint, bytes } => return self.join(endpoint).extend(bytes),
            UsbEvent::Done { endpoint, bytes } => {
                let mut all = core::mem::take(self.join(endpoint));
                all.extend(bytes);
                (endpoint, Ok(all))
            }
            UsbEvent::Failed { endpoint, problem } => {
                self.join(endpoint).clear();
                (endpoint, Err(problem))
            }
        };
        self.arrived.push((endpoint, answer));
    }

    pub fn begin_stream(&mut self, endpoint: u8) {
        self.streaming = Some(endpoint);
    }

    /// Its last packets no longer count.
    pub fn end_stream(&mut self) {
        self.streaming = None;
        self.packets.clear();
        self.has_broken = false;
    }

    /// The endpoint, the part of the memory and the lengths in it.
    pub fn next_packets(&mut self) -> Option<(u8, u8, Vec<u16>)> {
        let endpoint = self.streaming?;
        let (part, lengths) = self.packets.pop_front()?;
        Some((endpoint, part, lengths))
    }

    /// Whether the stream ended by itself. Says so once.
    pub fn has_broken(&mut self) -> bool {
        core::mem::take(&mut self.has_broken)
    }

    fn join(&mut self, endpoint: u8) -> &mut Vec<u8> {
        let known = self.parts.iter().position(|(other, _)| *other == endpoint);
        let index = known.unwrap_or_else(|| {
            self.parts.push((endpoint, Vec::new()));
            self.parts.len() - 1
        });
        &mut self.parts[index].1
    }

    fn take(&mut self, endpoint: u8) -> Option<Answer> {
        let mut all = self.arrived.iter();
        let index = all.position(|(other, _)| *other == endpoint)?;
        self.open.retain(|other| *other != endpoint);
        Some(self.arrived.remove(index).1)
    }
}

pub fn usb(state: &mut State, function: &str, given: &Given) -> Result<Value, String> {
    match function {
        "endpoints" => Ok(endpoints(&state.usb.endpoints)),
        "control" => control(state, given),
        "read" => read(state, given),
        "write" => write(state, given),
        _ => given.unknown("usb.endpoints, control, read and write"),
    }
}

fn endpoints(all: &[UsbEndpoint]) -> Value {
    let one = |endpoint: &UsbEndpoint| {
        let kind = match endpoint.kind {
            UsbKind::Bulk => "bulk",
            UsbKind::Interrupt => "interrupt",
        };
        let number = |number: u16| Value::Number(number.into());
        Value::new_object(Vec::from([
            ("address".into(), number(endpoint.address.into())),
            ("kind".into(), Value::new_text(kind)),
            ("size".into(), number(endpoint.size)),
            ("interface".into(), number(endpoint.interface.into())),
        ]))
    };
    Value::new_list(all.iter().map(one).collect())
}

/// Waits for the answer of an endpoint, `None` if it does not come in time.
fn answer(state: &mut State, endpoint: u8, time: Duration) -> Result<Option<Answer>, String> {
    let end = state.now() + time;
    loop {
        if let Some(answer) = state.usb.take(endpoint) {
            return Ok(Some(answer));
        }
        let left = end.saturating_sub(state.now());
        let event = state.outside().borrow_mut().answer(left)?;
        match event {
            Some(event) => state.usb.arrive(event),
            None => return Ok(None),
        }
    }
}

/// Sends a request and waits for its answer.
pub fn transfer(
    state: &mut State,
    request: UsbRequest,
    time: Duration,
) -> Result<Option<Answer>, String> {
    let endpoint = request.endpoint();
    // Nobody waits for an older one any more.
    while state.usb.take(endpoint).is_some() {}
    state.outside().borrow_mut().ask(request);
    answer(state, endpoint, time)
}

/// Turns the answer into what the program gets, `None` for a failure.
fn check(state: &mut State, given: &Given, answer: Answer) -> Result<Option<Vec<u8>>, String> {
    let reason = match answer {
        Ok(bytes) => return Ok(Some(bytes)),
        Err(UsbProblem::Locked) => {
            return Err(format!(
                "{} is locked for this request, because it could change the device for good \
                 or reach more than a driver may.",
                given.call
            ));
        }
        Err(UsbProblem::Wrong) => {
            return Err(format!("{} does not fit to this device.", given.call));
        }
        Err(UsbProblem::Refused) => "the device refused it",
        Err(UsbProblem::Failed) => "the transfer failed",
        Err(UsbProblem::Crowded) => "the bus has no room for it",
    };
    state.write(&format!("{}: {reason}", given.call));
    Ok(None)
}

fn control(state: &mut State, given: &Given) -> Result<Value, String> {
    let byte = |index, name| given.whole(index, name, 0..=0xFF);
    let word = |index, name| given.whole(index, name, 0..=0xFFFF);
    let kind = byte(0, "the kind")? as u8;
    let reads = kind & FROM_DEVICE != 0;
    let (data, length) = if reads {
        let length = given.whole(4, "the length", 0..=MAX_TRANSFER as i64)?;
        (Vec::new(), length as u16)
    } else {
        (given.bytes(4, "the data", MAX_USB)?, 0)
    };
    let request = UsbRequest::Control {
        kind,
        request: byte(1, "the request")? as u8,
        value: word(2, "the value")? as u16,
        index: word(3, "the index")? as u16,
        data,
        length,
    };
    let time = state.left();
    let Some(result) = transfer(state, request, time)? else {
        return Err(state.too_long());
    };
    Ok(match (check(state, given, result)?, reads) {
        (Some(bytes), true) => list(&bytes),
        (None, true) => Value::Null,
        (result, false) => Value::Flag(result.is_some()),
    })
}

fn endpoint(state: &State, given: &Given, reads: bool) -> Result<u8, String> {
    let fits = |endpoint: &&UsbEndpoint| (endpoint.address & FROM_DEVICE != 0) == reads;
    let known: Vec<u8> = state
        .usb
        .endpoints
        .iter()
        .filter(fits)
        .map(|it| it.address)
        .collect();
    let address = given.value(0).as_number();
    if let Some(&address) = known.iter().find(|&&it| Some(f64::from(it)) == address) {
        return Ok(address);
    }
    let known: Vec<String> = known.iter().map(|it| format!("0x{it:02X}")).collect();
    let needed = match known.as_slice() {
        [] => "an endpoint that this device does not have".into(),
        known => format!("one of {}", known.join(", ")),
    };
    given.wrong(&needed, "the endpoint", 0)
}

fn read(state: &mut State, given: &Given) -> Result<Value, String> {
    let endpoint = endpoint(state, given, true)?;
    let length = given.whole(1, "the length", 1..=MAX_TRANSFER as i64)? as u16;
    let time = given.whole(2, "the milliseconds", 0..=u32::MAX.into())?;
    let time = Duration::from_millis(time as u64);
    state.check_time(time)?;
    // What the last call did not wait for is still on its way.
    if !state.usb.open.contains(&endpoint) {
        state.usb.open.push(endpoint);
        let request = UsbRequest::Read { endpoint, length };
        state.outside().borrow_mut().ask(request);
    }
    let bytes = match answer(state, endpoint, time)? {
        Some(result) => check(state, given, result)?,
        None => None,
    };
    Ok(bytes.map_or(Value::Null, |bytes| list(&bytes)))
}

fn write(state: &mut State, given: &Given) -> Result<Value, String> {
    let endpoint = endpoint(state, given, false)?;
    let bytes = given.bytes(1, "the bytes", MAX_TRANSFER)?;
    let time = WRITE.min(state.left());
    // The device still has not taken the last one.
    if state.usb.open.contains(&endpoint) && answer(state, endpoint, time)?.is_none() {
        state.write(&format!("{}: the device takes nothing", given.call));
        return Ok(Value::Flag(false));
    }
    state.usb.open.push(endpoint);
    let mut rest = bytes.as_slice();
    loop {
        let (part, after) = rest.split_at(rest.len().min(MAX_USB));
        rest = after;
        let request = UsbRequest::Write {
            endpoint,
            bytes: part.into(),
            last: rest.is_empty(),
        };
        state.outside().borrow_mut().ask(request);
        if rest.is_empty() {
            break;
        }
    }
    let time = WRITE.min(state.left());
    let Some(result) = answer(state, endpoint, time)? else {
        state.write(&format!("{}: the device takes nothing", given.call));
        return Ok(Value::Flag(false));
    };
    let is_done = check(state, given, result)?.is_some();
    Ok(Value::Flag(is_done))
}

fn list(bytes: &[u8]) -> Value {
    let numbers = bytes.iter().map(|&byte| Value::Number(byte.into()));
    Value::new_list(numbers.collect())
}
