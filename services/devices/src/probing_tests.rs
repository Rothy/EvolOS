//! The helper with the code of a real device at the other end of the cable.

use std::time::Duration;

use evolos_device::{LISTENING_PIN, MEASURING_PIN, Refusal};
use evolos_fake_device::FakeDevice;
use evolos_protocol::{Probe, ProbeProblem, Probed, SerialEvent, SerialRequest};

use crate::{
    probing::{Found, Probing},
    tests::output,
};

const PORT: u32 = 3;
const STEP: Duration = Duration::from_millis(50);

struct Table {
    device: FakeDevice,
    probing: Probing,
    now: Duration,
    chat: Vec<Probed>,
    is_open: bool,
    is_mute: bool,
    is_over: bool,
}

impl Table {
    fn new(device: FakeDevice, probe: Probe) -> Table {
        let (probing, open) = Probing::new(1, PORT, probe, Duration::ZERO);
        let mut table = Table {
            device,
            probing,
            now: Duration::ZERO,
            chat: Vec::new(),
            is_open: false,
            is_mute: false,
            is_over: false,
        };
        table.take(vec![open]);
        table
    }

    fn take(&mut self, requests: Vec<SerialRequest>) {
        for request in requests {
            let events = match request {
                SerialRequest::Open { port, .. } => {
                    self.is_open = true;
                    vec![SerialEvent::Opened { port }]
                }
                SerialRequest::Close { .. } => {
                    self.is_open = false;
                    vec![]
                }
                SerialRequest::Write { port, bytes } => {
                    assert!(self.is_open);
                    let answer = self.device.arrived_by_cable(&bytes);
                    let parts = answer.chunks(9).filter(|_| !self.is_mute);
                    let parts = parts.map(|part| SerialEvent::Data {
                        port,
                        bytes: part.into(),
                    });
                    parts.collect()
                }
                SerialRequest::SetLines { .. } => panic!("the device must not start again"),
            };
            for event in events {
                let found = self.probing.event(event, self.now);
                self.found(found);
            }
        }
    }

    fn found(&mut self, found: Found) {
        self.chat.extend(found.chat);
        self.is_over |= found.is_over;
        self.take(found.driver);
    }

    fn wait(&mut self, time: Duration) {
        let end = self.now + time;
        while self.now < end {
            self.now += STEP;
            let found = self.probing.time(self.now);
            self.found(found);
        }
    }

    fn text(&self) -> String {
        let texts = self.chat.iter().map(|probed| match probed {
            Probed::Heard { text, .. } => &text[..],
            _ => "",
        });
        texts.collect()
    }
}

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn a_person_sees_the_voltage_while_the_wire_moves() {
    let mut table = Table::new(FakeDevice::new(&[]), Probe::Voltage);
    table.wait(SECOND);
    assert!(table.chat.len() > 3);
    table.device.board.apply(MEASURING_PIN, 595);
    table.wait(SECOND);
    let Some(Probed::Voltage(voltage)) = table.chat.last() else {
        panic!("{:?}", table.chat);
    };
    assert_eq!(voltage.at_contact().mean, 3299);
    let last = table.probing.stop();
    table.take(last);
    assert!(!table.is_open);
}

#[test]
fn it_hears_what_a_board_says() {
    let mut table = Table::new(FakeDevice::new(&[]), Probe::Listen);
    table.wait(SECOND);
    assert_eq!(table.chat, [Probed::Listening], "nothing new, no message");
    let line = "Boot 1.0\r\n\x1b[2Jready\n".repeat(40);
    table.device.board.say(115_200, line.as_bytes());
    table.wait(SECOND);
    assert_eq!(table.text(), "Boot 1.0\n·[2Jready\n".repeat(40));
    let last = table.probing.stop();
    table.take(last);
    table.device.board.say(115_200, b"lost");
    let (device, count) = (table.device, table.chat.len());
    let mut table = Table::new(device, Probe::Listen);
    table.wait(SECOND);
    assert_eq!((table.text().as_str(), count > 1), ("", true));
}

#[test]
fn it_goes_on_after_the_helper_started_again() {
    let mut table = Table::new(FakeDevice::new(&[]), Probe::Listen);
    table.wait(SECOND);
    table.device.start();
    table.wait(SECOND);
    table.device.board.say(9600, b"here");
    table.wait(SECOND);
    assert_eq!(table.text(), "here");
    assert!(!table.is_over);
}

#[test]
fn every_problem_ends_it_and_frees_the_port() {
    let mut table = Table::new(FakeDevice::new(&[output("lamp", 3)]), Probe::Voltage);
    table.wait(SECOND);
    let refused = ProbeProblem::Refused(Refusal::PinInUse);
    assert_eq!(table.chat, [Probed::Failed(refused)]);
    assert!(table.is_over && !table.is_open);

    let mut table = Table::new(
        FakeDevice::new(&[output("lamp", LISTENING_PIN)]),
        Probe::Voltage,
    );
    table.is_mute = true;
    table.wait(10 * SECOND);
    let last = table.chat.last();
    assert_eq!(last, Some(&Probed::Failed(ProbeProblem::Silent)));
    assert!(table.is_over && !table.is_open);

    let mut table = Table::new(FakeDevice::new(&[]), Probe::Voltage);
    let gone = table
        .probing
        .event(SerialEvent::Gone { port: PORT }, SECOND);
    table.found(gone);
    let last = table.chat.last();
    assert_eq!(last, Some(&Probed::Failed(ProbeProblem::Unplugged)));
    let count = table.chat.len();
    table.wait(10 * SECOND);
    assert_eq!(table.chat.len(), count, "it says so once");
}
