//! Measures and listens on an unknown board, until the person ends it.

use std::{
    io::{Write, stdout},
    thread::sleep,
    time::Duration,
};

use evolos_cable::{heard, voltage};
use evolos_device::{Ear, LISTENING_PIN, Reply, Request};

use super::{Device, answer};

const AGAIN: Duration = Duration::from_millis(200);
/// While nothing new arrives.
const REST: Duration = Duration::from_millis(50);

impl Device {
    /// Shows every new value while a person moves the wire.
    pub fn voltages(&mut self, pin: u8) -> Result<String, String> {
        let request = Request::Voltage(pin);
        let mut last = None;
        loop {
            let text = match self.ask(&request)? {
                Reply::Voltage(measured) => voltage(measured),
                other => return answer(&request, &other),
            };
            if last.as_ref() != Some(&text) {
                println!("{text}");
                last = Some(text);
            }
            sleep(AGAIN);
        }
    }

    pub fn listen(&mut self, speed: Option<u32>) -> Result<String, String> {
        let pin = LISTENING_PIN;
        let request = Request::Listen(Some(Ear { pin, speed }));
        match self.ask(&request)? {
            Reply::Listening(_) => {}
            other => return answer(&request, &other),
        }
        eprintln!("Pin {pin} listens. Start the other device now. Ctrl+C ends this.");
        let (mut from, mut known, mut faults) = (0, None, 0);
        loop {
            let request = Request::Heard(from);
            let new = match self.ask(&request)? {
                Reply::Heard(new) => new,
                other => return answer(&request, &other),
            };
            if new.speed != known {
                known = new.speed;
                if let Some(speed) = known {
                    eprintln!("The speed is {speed}.");
                }
            }
            if new.start > from {
                eprintln!("\n{} characters are missing here.", new.start - from);
            }
            if new.faults > faults && faults == 0 {
                eprintln!("\nSome of it is not readable. The speed can be wrong.");
            }
            faults = new.faults;
            from = new.start.saturating_add(new.text.len() as u32);
            print!("{}", heard(&new.text));
            stdout().flush().map_err(|error| error.to_string())?;
            if new.text.is_empty() {
                sleep(REST);
            }
        }
    }
}
