//! Talks to a device with EvolOS Embedded over USB.

mod hidden;

use std::{
    io::{ErrorKind, Read, Write},
    process::ExitCode,
    thread::sleep,
    time::{Duration, Instant},
};

use evolos_cable::{about, description, listed, network, refusal, task};
use evolos_device::{
    Access, Change, Functions, Name, Password, Reply, Request, VERSION,
    frame::{self, MAX_FRAME, Receiver},
};
use serialport::{SerialPort, SerialPortType};

const HELP: &str = "\
cable [--port PORT] COMMAND

  ports               list the connected chips
  about               chip, version, free memory and the last start
  functions           what is connected
  describe FILE       replace the description, see embedded/cable/boards
  switch NAME on|off  switch an output
  read NAME           read an input or an output
  watch NAME          show every change until you press Ctrl+C
  wifi                how the device is connected
  wifi join NETWORK   try another network, and keep it if it works
  wifi leave          forget the network and its password";

/// The USB interface that is part of the chips of Espressif.
const ESPRESSIF: (u16, u16) = (0x303A, 0x1001);
const ANSWER: Duration = Duration::from_secs(2);
/// Longer than a device tries another network.
const JOIN: Duration = Duration::from_secs(120);

fn main() -> ExitCode {
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    let port = arguments
        .iter()
        .position(|argument| argument == "--port")
        .and_then(|index| {
            arguments.remove(index);
            (index < arguments.len()).then(|| arguments.remove(index))
        });
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match run(port, &arguments) {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(port: Option<String>, arguments: &[&str]) -> Result<String, String> {
    let request = match arguments {
        ["ports"] => return Ok(ports()?.join("\n")),
        ["about"] => Request::About,
        ["functions"] => Request::Functions,
        ["describe", file] => {
            let text = std::fs::read_to_string(file).map_err(|error| format!("{file}: {error}"))?;
            Request::Describe(description(&text)?)
        }
        ["switch", name, state @ ("on" | "off")] => Request::Switch {
            name: named(name)?,
            on: *state == "on",
        },
        ["wifi"] => Request::Network,
        ["wifi", "leave"] => Request::Leave,
        ["wifi", "join", name] => Request::Join(access(name)?),
        ["read" | "watch", name] => Request::Read { name: named(name)? },
        _ => return Err(HELP.into()),
    };
    let mut cable = Cable::open(port)?;
    if arguments[0] == "watch" {
        return cable.watch(&request);
    }
    let mut reply = cable.ask(&request)?;
    let end = Instant::now() + JOIN;
    while let Reply::Network(status) = &reply
        && matches!(status.change, Change::Trying(_))
        && Instant::now() < end
    {
        sleep(Duration::from_millis(500));
        reply = cable.ask(&Request::Network)?;
    }
    if let (Request::Join(_), Reply::Network(status)) = (&request, &reply)
        && matches!(status.change, Change::Failed(..))
    {
        return Err(network(status));
    }
    answer(&request, &reply)
}

fn named(name: &str) -> Result<Name, String> {
    name.try_into()
        .map_err(|_| format!("No function has a name as long as \"{name}\"."))
}

/// Asks for the password, so that it is neither on the screen nor in the
/// history of the terminal.
fn access(name: &str) -> Result<Access, String> {
    let short = name
        .try_into()
        .map_err(|_| "The name of a network has at most 32 bytes.")?;
    let password = hidden::ask(&format!("Password of \"{name}\" (hidden): "))?;
    let password = password
        .as_str()
        .try_into()
        .map_err(|_| "This password is too long.")?;
    Ok(Access {
        name: short,
        password: Password(password),
    })
}

fn answer(request: &Request, reply: &Reply) -> Result<String, String> {
    let sent: Option<&Functions> = match request {
        Request::Describe(functions) => Some(functions),
        _ => None,
    };
    Ok(match reply {
        Reply::About(facts) => about(facts),
        Reply::Functions(functions) => listed(functions),
        Reply::Described(cautions) => {
            let mut text = String::from("Saved. All outputs are in their safe state.");
            for caution in cautions {
                text += &format!("\nNote on \"{}\": {}.", caution.name, task(caution.task));
            }
            text
        }
        Reply::State { on } => match request {
            Request::Switch { on: wanted, .. } if wanted != on => {
                return Err(format!(
                    "The pin did not follow. It is still {}. Something connected may hold it.",
                    state(*on)
                ));
            }
            _ => state(*on).into(),
        },
        Reply::Network(status) => network(status),
        Reply::Refused(why) => return Err(refusal(why, sent)),
    })
}

fn state(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn ports() -> Result<Vec<String>, String> {
    let found: Vec<_> = serialport::available_ports()
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|port| {
            matches!(&port.port_type, SerialPortType::UsbPort(usb) if (usb.vid, usb.pid) == ESPRESSIF)
        })
        .map(|port| port.port_name)
        .collect();
    if found.is_empty() {
        Err("No chip is connected.".into())
    } else {
        Ok(found)
    }
}

struct Cable {
    port: Box<dyn SerialPort>,
    receiver: Receiver,
    number: u16,
}

impl Cable {
    fn open(port: Option<String>) -> Result<Self, String> {
        let name = match port {
            Some(name) => name,
            None => match &ports()?[..] {
                [only] => only.clone(),
                several => {
                    return Err(format!("Choose one with --port: {}", several.join(", ")));
                }
            },
        };
        let port = serialport::new(&name, 115_200)
            .timeout(Duration::from_millis(50))
            .open()
            .map_err(|error| format!("{name}: {error}"))?;
        Ok(Self {
            port,
            receiver: Receiver::new(),
            number: 0,
        })
    }

    fn ask(&mut self, request: &Request) -> Result<Reply, String> {
        self.number = self.number.wrapping_add(1);
        let mut buffer = [0; MAX_FRAME];
        let data = frame::write(self.number, request, &mut buffer).ok_or("This is too long.")?;
        self.port
            .write_all(data)
            .map_err(|error| error.to_string())?;
        let end = Instant::now() + ANSWER;
        let mut data = [0; 256];
        while Instant::now() < end {
            let count = match self.port.read(&mut data) {
                Ok(count) => count,
                Err(error) if error.kind() == ErrorKind::TimedOut => continue,
                Err(error) => return Err(error.to_string()),
            };
            for &byte in &data[..count] {
                match self.receiver.push::<Reply>(byte) {
                    Some(frame) if frame.number == self.number => {
                        return frame.content.ok_or_else(|| {
                            format!(
                                "The device speaks version {}, not {VERSION}.",
                                frame.version
                            )
                        });
                    }
                    _ => {}
                }
            }
        }
        Err("The device does not answer. Is EvolOS Embedded installed on it?".into())
    }

    fn watch(&mut self, request: &Request) -> Result<String, String> {
        let mut last = None;
        loop {
            let text = answer(request, &self.ask(request)?)?;
            if last.as_ref() != Some(&text) {
                println!("{text}");
                last = Some(text);
            }
            sleep(Duration::from_millis(20));
        }
    }
}
