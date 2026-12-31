//! Talks to a device with EvolOS Embedded over USB, and over the network
//! once it is paired.

mod contacts;
mod hidden;
mod known;
mod memory;
mod pack;
mod port;
mod remote;

use std::{
    io::{ErrorKind, Read, Write},
    net::IpAddr,
    process::ExitCode,
    thread::sleep,
    time::{Duration, Instant},
};

use evolos_cable::{
    about, description, events, health, heard, key, list, listed, looked, managers, measuring_pin,
    network, networks, owners, part, permits, picture, publishers, refusal, rights, rule, rules,
    speed, status, targets, task, voltage,
};
use evolos_device::{
    Access, Change, Functions, Kind, LastUpdate, Link, Managers, Name, NetworkStatus, Owner, PART,
    Password, Permit, PublicKey, Publisher, Refusal, Reply, Request, Rights, Rule, Target, Used,
    VERSION, Values,
    frame::{self, Frame, MAX_FRAME, Receiver},
};
use evolos_recognize::{Adapter, Look, adapter};
use port::look_at;
use remote::Remote;
use serialport::{SerialPort, SerialPortType};

const HELP: &str = "\
cable [--port PORT | --device NAME] COMMAND

  ports               list the connected chips
  look                what is connected, also without EvolOS Embedded. Only
                      reads, but starts other devices again
  look chip           the same, but always asks the chip itself
  about               chip, version, free memory and the last start
  functions           what is connected
  describe FILE       replace the description, see embedded/cable/boards
  switch NAME on|off  switch an output
  read NAME           read an input or an output
  watch NAME          show every change until you press Ctrl+C
  state NAME          what is desired, what is reported, and why they differ
  rules               what the device does by itself
  rule OUTPUT repeat ON OFF
                      on and off again and again. All times are in seconds
  rule OUTPUT pressed INPUT TIME
                      on for this time when the input goes on
  rule OUTPUT measured ADDRESS VALUE ON OFF
                      on and off at these values of a part on the bus
                      After each of them, longest TIME sets a limit
  rule OUTPUT stop|start|remove
                      keep the rule without running it, run it, remove it
  resume OUTPUT       give an output that you switched back to its rule
  connect OUTPUT DEVICE FUNCTION
                      let the rules of this device use a function of another
                      one, under the name OUTPUT. Both have to be paired
  disconnect OUTPUT   use it no longer
  targets             which functions of other devices this one uses
  permits             which other devices may use something here
  forbid KEY FUNCTION allow it no longer
  events              what the outputs did last
  managers            which EvolOS manage the device together, and which one leads
  lead NUMBER         lead from now on, if this PC is one of them
  parts               what is on the bus, and what it measures
  health              since when each part works or is gone
  screen              what the device shows on its screen
  voltage [PIN]       the voltage at a contact of an unknown board, until you
                      press Ctrl+C. Needs two resistors, see
                      embedded/README.md
  listen [SPEED]      what the serial port of an unknown board says. Finds the
                      speed by itself. Only for contacts up to 3.3 V, so
                      measure first
  listen end          let go of the wire
  wifi                how the device is connected
  wifi join NETWORK   try another network, and keep it if it works
  wifi leave          forget all networks and their passwords
  wifi networks       the two networks that the device knows, and which it uses
  wifi prepare NETWORK
                      keep a second network for when the first does not work. It
                      can have the same name and a new password
  wifi move NETWORK   go to another network, and come back unless somebody
                      confirms it there within two minutes
  wifi confirm first|second|trial [keep]
                      stay in this network and forget the other one, or keep it
                      as the second. Only with --device
  name NAME           give the device a name
  owners              the key of the device, and who may use it
  update FILE         sign a firmware, send it and see whether it works
  pack FILE FOLDER    sign a firmware and write it into this folder, for EvolOS.
                      It looks for it in the folder EVOLOS on its stick
  publishers          whose firmware the device takes

Only over the cable:

  pair NAME           name the device and make this PC an owner and a
                      publisher, so that --device NAME reaches it over the
                      network
  owners add NAME KEY RIGHTS
                      add an owner, for example with observe,control
  owners remove KEY   remove an owner
  managers set NAME ...
                      these owners manage the device together. The first one
                      leads. Whoever is left out loses all access
  managers end        no longer, and only the leader stays an owner
  publishers add NAME KEY
                      take firmware that somebody else signs
  publishers remove KEY
                      take it no longer
  forget              forget everything, for example before selling it

For every board with a chip that EvolOS Embedded knows, only with --port:

  save FILE           save everything that is in its memory
  replace FILE OLD    save the memory to OLD, then replace all of it with FILE,
                      which can be such an OLD or come from
                      python tools/embedded.py CHIP --save-all FILE";

/// The USB interface that is part of the chips of Espressif.
const ESPRESSIF: (u16, u16) = (0x303A, 0x1001);
const ANSWER: Duration = Duration::from_secs(2);
/// Longer than a device needs to save a part of a firmware.
const SAVED: Duration = Duration::from_millis(700);
/// How often a part of a firmware is sent before the update ends.
const TRIES: usize = 8;
/// Before it installs a firmware, a device reads all of it again.
const INSTALLED: Duration = Duration::from_secs(15);

fn patience(request: &Request) -> Duration {
    match request {
        Request::Install => INSTALLED,
        Request::Part { .. } => SAVED,
        _ => ANSWER,
    }
}
/// A new device makes its key in the first moments.
const KEY: Duration = Duration::from_secs(5);
/// Longer than a device waits before it goes back, and starts twice.
const TRIAL: Duration = Duration::from_secs(6 * 60);
/// Longer than a device tries another network.
const JOIN: Duration = Duration::from_secs(200);

fn main() -> ExitCode {
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    let port = option(&mut arguments, "--port");
    let device = option(&mut arguments, "--device");
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match run(port, device, &arguments) {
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

fn option(arguments: &mut Vec<String>, name: &str) -> Option<String> {
    let index = arguments.iter().position(|argument| argument == name)?;
    arguments.remove(index);
    (index < arguments.len()).then(|| arguments.remove(index))
}

fn run(port: Option<String>, device: Option<String>, arguments: &[&str]) -> Result<String, String> {
    let open = || match &device {
        Some(name) => Remote::open(name).map(|remote| Device::new(Way::Network(remote))),
        None => Cable::open(port.clone()).map(|cable| Device::new(Way::Cable(cable.into()))),
    };
    let request = match arguments {
        ["ports"] => return Ok(ports()?.join("\n")),
        ["look"] => return look(port.as_deref(), Look::new),
        ["look", "chip"] => return look(port.as_deref(), Look::at_chip),
        ["save", file] => return memory::save(chosen(&port)?, file),
        ["replace", new, old] => return memory::replace(chosen(&port)?, new, old),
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
        ["wifi", "networks"] => Request::Networks,
        ["wifi", "prepare", name] => Request::Prepare(access(name)?),
        ["wifi", "move", name] => Request::Move(access(name)?),
        ["wifi", "confirm", which, rest @ ..] if matches!(rest, [] | ["keep"]) => {
            Request::Confirm {
                which: match *which {
                    "first" => Used::First,
                    "second" => Used::Second,
                    "trial" => Used::Trial,
                    _ => return Err(HELP.into()),
                },
                keep_other: !rest.is_empty(),
            }
        }
        ["name", name] => Request::Rename(named(name)?),
        ["state", name] => Request::Status(named(name)?),
        ["rules"] => Request::Rules,
        ["rule", name, "remove"] => Request::RemoveRule(named(name)?),
        ["rule", name, word @ ("stop" | "start")] => {
            return open()?.let_rule_run(&named(name)?, *word == "start");
        }
        ["rule", name, words @ ..] => Request::SetRule(rule(named(name)?, words)?),
        ["resume", name] => Request::Resume(named(name)?),
        ["connect", output, other, function] => {
            return open()?.connect(&named(output)?, other, &named(function)?);
        }
        ["disconnect", output] => Request::RemoveTarget(named(output)?),
        ["targets"] => Request::Targets,
        ["permits"] => Request::Permits,
        ["forbid", text, function] => Request::Forbid(Permit {
            key: key(text)?,
            function: named(function)?,
        }),
        ["events"] => Request::Events(0),
        ["health"] => Request::Health,
        ["parts"] => return open()?.parts(),
        ["screen"] => return open()?.screen(),
        ["voltage", pin @ ..] => {
            let pin = measuring_pin(pin)?;
            return open()?.voltages(pin);
        }
        ["listen", "end"] => Request::Listen(None),
        ["listen", words @ ..] => {
            let speed = speed(words)?;
            return open()?.listen(speed);
        }
        ["pair", name] => return open()?.pair(&named(name)?),
        ["update", file] => return update(&open, file),
        ["pack", file, folder] => return pack::pack(file, folder),
        ["publishers"] => Request::Publishers,
        ["publishers", "add", name, text] => Request::Trust(Publisher {
            key: key(text)?,
            name: named(name)?,
        }),
        ["publishers", "remove", text] => Request::Distrust(key(text)?),
        ["owners"] => Request::Owners,
        ["owners", "add", name, text, words] => Request::AddOwner(Owner {
            key: key(text)?,
            name: named(name)?,
            rights: rights(words)?,
        }),
        ["owners", "remove", text] => Request::RemoveOwner(key(text)?),
        ["managers"] => Request::Managers,
        ["managers", "set", all @ ..] if !all.is_empty() => {
            let mut device = open()?;
            let Reply::Owners { owners, .. } = device.ask(&Request::Owners)? else {
                return Err("The device did not tell its owners.".into());
            };
            let request = Request::SetManagers(list(&owners, all)?);
            let reply = device.ask(&request)?;
            return answer(&request, &reply);
        }
        ["managers", "end"] => Request::SetManagers(Managers::default()),
        ["lead", number] => Request::Lead(
            number
                .parse()
                .map_err(|_| "The number of a leader is a whole number.")?,
        ),
        ["forget"] => Request::Forget,
        ["read" | "watch", name] => Request::Read { name: named(name)? },
        _ => return Err(HELP.into()),
    };
    let mut device = open()?;
    if arguments[0] == "watch" {
        return device.watch(&request);
    }
    let mut reply = device.ask(&request)?;
    let end = Instant::now() + JOIN;
    while is_trying(&request, &reply) && Instant::now() < end {
        sleep(Duration::from_millis(500));
        match device.ask(&Request::Network) {
            Ok(next) => reply = next,
            // The device has left the network that carried this connection.
            Err(_) => {
                if let Ok(new) = open() {
                    device = new;
                }
            }
        }
    }
    if let (Request::Join(_) | Request::Move(_), Reply::Network(status)) = (&request, &reply)
        && matches!(status.change, Change::Failed(..))
    {
        return Err(network(status));
    }
    answer(&request, &reply)
}

/// Sends a firmware, and waits until the device runs it or went back.
fn update(open: &dyn Fn() -> Result<Device, String>, file: &str) -> Result<String, String> {
    let content = std::fs::read(file).map_err(|error| format!("{file}: {error}"))?;
    let offer = pack::offer(&content)?;
    let firmware = offer.firmware.clone();
    let mut device = open()?;
    let start = Instant::now();
    let mut request = Request::Update(offer);
    let mut shown = None;
    let mut lost = 0;
    loop {
        match device.ask_again(&request, &mut lost)? {
            Reply::Next(next) if next < firmware.length => {
                let percent = u64::from(next) * 100 / u64::from(firmware.length);
                if shown != Some(percent / 10) {
                    println!("{percent} %");
                    shown = Some(percent / 10);
                }
                let rest = &content[next as usize..];
                request = Request::Part {
                    start: next,
                    data: rest.iter().copied().take(PART).collect(),
                };
            }
            Reply::Next(_) => request = Request::Install,
            Reply::Installing => break,
            other => return answer(&request, &other),
        }
    }
    drop(device);
    println!(
        "Sent in {} s. The device starts again.",
        start.elapsed().as_secs()
    );
    if lost > 0 {
        println!("Parts that had to be sent again: {lost}");
    }
    let end = Instant::now() + TRIAL;
    loop {
        sleep(Duration::from_secs(3));
        let reply = open().and_then(|mut device| device.ask(&Request::About));
        match reply {
            Ok(Reply::About(about)) if about.update == LastUpdate::WentBack => {
                return Err(format!(
                    "The new firmware did not work. The device went back to {}.",
                    about.firmware
                ));
            }
            Ok(Reply::About(about)) => {
                return Ok(format!("The device runs firmware {} now.", about.firmware));
            }
            _ if Instant::now() > end => {
                return Err("The device did not come back.".into());
            }
            _ => {}
        }
    }
}

fn named(name: &str) -> Result<Name, String> {
    name.try_into()
        .map_err(|_| format!("A name has at most 24 bytes, so \"{name}\" is too long."))
}

/// Asks for the password, so that it is neither on the screen nor in the
/// history of the terminal.
/// Whether the device is still on its way into another network.
fn is_trying(request: &Request, reply: &Reply) -> bool {
    match reply {
        Reply::Networks(_) => matches!(request, Request::Move(_)),
        Reply::Network(status) => {
            matches!(status.change, Change::Trying(_))
                && !matches!(status.link, Link::Connected { .. })
        }
        _ => false,
    }
}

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
        Reply::Networks(all) => networks(all),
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
                    "The pin did not follow. It is still {}. The command state says more.",
                    state(*on)
                ));
            }
            _ => state(*on).into(),
        },
        Reply::Status(both) => status(both),
        Reply::Rules(list) => rules(list),
        Reply::Permits(list) => permits(list),
        Reply::Targets(list) => targets(list),
        Reply::Events(list) => events(list),
        Reply::Health(all) => health(all),
        Reply::Managers(list) => managers(list),
        Reply::Network(status) => network(status),
        Reply::Renamed => "Saved.".into(),
        Reply::Owners { key, owners: list } => owners(key.as_ref(), list),
        Reply::Publishers(list) => publishers(list),
        Reply::Next(_) | Reply::Installing => "Started.".into(),
        Reply::Voltage(measured) => voltage(*measured),
        Reply::Listening(true) => "The device listens.".into(),
        Reply::Listening(false) => "The device listens no longer.".into(),
        Reply::Heard(new) => heard(&new.text),
        // `parts` and `screen` ask for these and show them themselves.
        Reply::Found(_) | Reply::Measured(_) | Reply::Picture(_) => "Done.".into(),
        Reply::Forgotten => {
            "The device forgot its owners, publishers, network, name, description and key.".into()
        }
        Reply::Refused(why) => return Err(refusal(why, sent)),
    })
}

fn state(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// Nobody should replace the memory of a board by not saying which one.
fn chosen(port: &Option<String>) -> Result<&str, String> {
    port.as_deref()
        .ok_or_else(|| "Choose the board with --port.".into())
}

type Start = fn(Option<Adapter>) -> Look;

/// Without a port, all adapters are listed, but only the USB connection inside a
/// chip of Espressif is opened: anything can be behind the others.
fn look(wanted: Option<&str>, start: Start) -> Result<String, String> {
    let ports = serialport::available_ports().map_err(|error| error.to_string())?;
    let mut lines = Vec::new();
    for port in ports {
        let SerialPortType::UsbPort(usb) = &port.port_type else {
            continue;
        };
        let name = port.port_name;
        if wanted.is_some_and(|wanted| !wanted.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let adapter = adapter(usb.vid, usb.pid, usb.product.as_deref().unwrap_or(""));
        let text = if wanted.is_some() || adapter == Some(Adapter::Espressif) {
            match look_at(&name, start(adapter)) {
                Ok(answer) => looked(&answer),
                Err(error) => error,
            }
        } else {
            match adapter {
                Some(Adapter::Other(what)) => what.into(),
                Some(Adapter::Bridge(what)) => format!(
                    "a serial adapter ({what}). Look behind it with --port {name}, if a restart \
                     does no harm"
                ),
                _ => format!("unknown, USB {:04x}:{:04x}", usb.vid, usb.pid),
            }
        };
        lines.push(format!("{name}: {text}"));
    }
    if lines.is_empty() {
        return Err("Nothing is connected.".into());
    }
    Ok(lines.join("\n\n"))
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

enum Way {
    Cable(Box<Cable>),
    Network(Remote),
}

struct Device {
    way: Way,
    number: u16,
}

struct Cable {
    port: Box<dyn SerialPort>,
    receiver: Receiver,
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
        })
    }

    fn ask(&mut self, number: u16, request: &Request) -> Result<Option<Frame<Reply>>, String> {
        let mut buffer = [0; MAX_FRAME];
        let data = frame::write(number, request, &mut buffer).ok_or("This is too long.")?;
        self.port
            .write_all(data)
            .map_err(|error| error.to_string())?;
        let end = Instant::now() + patience(request);
        let mut data = [0; 256];
        while Instant::now() < end {
            let count = match self.port.read(&mut data) {
                Ok(count) => count,
                Err(error) if error.kind() == ErrorKind::TimedOut => continue,
                Err(error) => return Err(error.to_string()),
            };
            for &byte in &data[..count] {
                match self.receiver.push::<Reply>(byte) {
                    Some(frame) if frame.number == number => return Ok(Some(frame)),
                    _ => {}
                }
            }
        }
        Ok(None)
    }
}

impl Device {
    fn new(way: Way) -> Self {
        Self { way, number: 0 }
    }

    fn ask(&mut self, request: &Request) -> Result<Reply, String> {
        self.ask_once(request)?
            .ok_or_else(|| "The device does not answer. Is EvolOS Embedded installed on it?".into())
    }

    /// Sends the parts of a firmware again if a cable loses one. The device
    /// takes each part only once. Everything else is asked once.
    fn ask_again(&mut self, request: &Request, lost: &mut u32) -> Result<Reply, String> {
        if matches!(self.way, Way::Cable(_))
            && matches!(request, Request::Update(_) | Request::Part { .. })
        {
            for _ in 1..TRIES {
                if let Some(reply) = self.ask_once(request)? {
                    return Ok(reply);
                }
                *lost += 1;
            }
        }
        self.ask(request)
    }

    /// `None` if no answer came in time.
    fn ask_once(&mut self, request: &Request) -> Result<Option<Reply>, String> {
        self.number = self.number.wrapping_add(1);
        let frame = match &mut self.way {
            Way::Cable(cable) => cable.ask(self.number, request),
            Way::Network(remote) => remote.ask(self.number, request),
        }?;
        let Some(frame) = frame else {
            return Ok(None);
        };
        let version = frame.version;
        frame
            .content
            .map(Some)
            .ok_or_else(|| format!("The device speaks version {version}, not {VERSION}."))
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

    fn parts(&mut self) -> Result<String, String> {
        let request = Request::Search;
        let found = match self.ask(&request)? {
            Reply::Found(found) => found,
            other => return answer(&request, &other),
        };
        let mut lines = Vec::new();
        for one in &found {
            let values = match self.ask(&Request::Measure(one.address))? {
                Reply::Measured(values) => values,
                _ => Values::new(),
            };
            lines.push(part(one, &values));
        }
        if lines.is_empty() {
            return Ok("No known part answers on the bus.".into());
        }
        Ok(lines.join("\n"))
    }

    /// Introduces two devices. The other one has to agree first.
    fn connect(&mut self, output: &Name, other: &str, function: &Name) -> Result<String, String> {
        let known = known::device(other)?;
        let me = match self.ask(&Request::Owners)? {
            Reply::Owners { key: Some(key), .. } => key,
            Reply::Owners { key: None, .. } => return Err("The device has no key yet.".into()),
            reply => return answer(&Request::Owners, &reply),
        };
        let mut there = Self::new(Way::Network(Remote::open(other)?));
        let functions = match there.ask(&Request::Functions)? {
            Reply::Functions(functions) => functions,
            reply => return answer(&Request::Functions, &reply),
        };
        let mut all = functions.iter();
        let safe = all
            .find(|it| it.name.eq_ignore_ascii_case(function))
            .and_then(|it| match it.kind {
                Kind::Output { safe, .. } => Some(safe),
                _ => None,
            })
            .ok_or_else(|| format!("\"{other}\" has no output \"{function}\"."))?;
        let permit = Request::Permit(Permit {
            key: me,
            function: function.clone(),
        });
        let reply = there.ask(&permit)?;
        answer(&permit, &reply)?;
        let mut places = known.addresses.iter();
        let request = Request::SetTarget(Target {
            name: output.clone(),
            key: known.key,
            ipv6: places.clone().find_map(|place| match place {
                IpAddr::V6(place) => Some(*place),
                IpAddr::V4(_) => None,
            }),
            ipv4: places.find_map(|place| match place {
                IpAddr::V4(place) => Some(*place),
                IpAddr::V6(_) => None,
            }),
            function: function.clone(),
            safe,
        });
        let reply = self.ask(&request)?;
        answer(&request, &reply)
    }

    fn let_rule_run(&mut self, output: &Name, runs: bool) -> Result<String, String> {
        let kept = match self.ask(&Request::Rules)? {
            Reply::Rules(kept) => kept,
            other => return answer(&Request::Rules, &other),
        };
        let mine = kept
            .into_iter()
            .find(|rule| rule.output.eq_ignore_ascii_case(output))
            .ok_or_else(|| refusal(&Refusal::NoRule, None))?;
        let request = Request::SetRule(Rule { runs, ..mine });
        let reply = self.ask(&request)?;
        answer(&request, &reply)
    }

    fn screen(&mut self) -> Result<String, String> {
        const TRIES: usize = 5;
        for _ in 0..TRIES {
            let mut dots = Vec::new();
            let mut turns = Vec::new();
            loop {
                let request = Request::Picture {
                    start: dots.len() as u16,
                };
                let part = match self.ask(&request)? {
                    Reply::Picture(part) => part,
                    other => return answer(&request, &other),
                };
                dots.extend(&part.dots);
                turns.push(part.turn);
                if part.dots.is_empty() {
                    if turns.iter().all(|turn| *turn == turns[0]) {
                        return Ok(picture(part.width.into(), &dots));
                    }
                    break;
                }
            }
        }
        Err("The picture changed all the time. Try it again.".into())
    }

    fn pair(&mut self, name: &Name) -> Result<String, String> {
        if let Way::Network(_) = self.way {
            return Err("Pairing needs the cable.".into());
        }
        let me = Owner {
            key: PublicKey(*known::identity()?.public()),
            name: named("Development PC")?,
            rights: Rights::ALL,
        };
        let publisher = Publisher {
            key: PublicKey(known::publisher()?.public()),
            name: me.name.clone(),
        };
        for request in [
            Request::Rename(name.clone()),
            Request::AddOwner(me),
            Request::Trust(publisher),
        ] {
            answer(&request, &self.ask(&request)?)?;
        }
        let end = Instant::now() + KEY;
        let key = loop {
            match self.ask(&Request::Owners)? {
                Reply::Owners { key: Some(key), .. } => break key,
                _ if Instant::now() > end => return Err("The device has no key yet.".into()),
                _ => sleep(Duration::from_millis(200)),
            }
        };
        let addresses = match self.ask(&Request::Network)? {
            Reply::Network(NetworkStatus {
                link: Link::Connected { addresses, .. },
                ..
            }) => addresses.to_vec(),
            _ => Vec::new(),
        };
        let note = if addresses.is_empty() {
            "\nIt has no Wi-Fi yet. Join one and pair again, so that this PC knows its address."
        } else {
            ""
        };
        known::keep(name, &known::Device { key, addresses })?;
        Ok(format!("Paired with \"{name}\".{note}"))
    }
}
