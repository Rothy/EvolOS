//! Starts a controller, reads from its disks and writes to the opened ones.

use crate::{
    queue::{Command, MOST_ENTRIES, Queue},
    registers::*,
};
use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{DeviceMemory, Memory};
use evolos_protocol::BLOCK;

/// Pages of memory a controller needs.
pub const PAGES: usize = 5;
/// Settings on the stick wait as long as a disk does not answer.
const LONGEST: Duration = Duration::from_secs(5);
/// The manager waits longer than this for all disks together.
const LONGEST_REST: Duration = Duration::from_secs(8);
const PAUSE: Duration = Duration::from_millis(1);
/// Most answers come before the first pause would end.
const QUICK_LOOKS: usize = 2000;
/// Disks for PCs have one.
const MOST_NAMESPACES: u32 = 256;
const MOST_DISKS: usize = 8;

const DELETE_COMMANDS: u8 = 0x00;
const CREATE_COMMANDS: u8 = 0x01;
const DELETE_ANSWERS: u8 = 0x04;
const CREATE_ANSWERS: u8 = 0x05;
const IDENTIFY: u8 = 0x06;
const SET_FEATURES: u8 = 0x09;
/// For the queue of the disks, where the numbers mean something else.
const FLUSH: u8 = 0x00;
const WRITE: u8 = 0x01;
const READ: u8 = 0x02;

const THE_NAMESPACE: u32 = 0;
const THE_CONTROLLER: u32 = 1;
const NUMBER_OF_QUEUES: u32 = 7;
const IN_ONE_PIECE: u32 = 1;
/// Blocks that fit into the page for data.
pub const AT_ONCE: usize = 4096 / BLOCK;

#[derive(Debug, PartialEq, Eq)]
pub enum Fault {
    /// Only this command failed.
    Refused(u16),
    /// The controller is of no use any more. Continues the sentence "it ...".
    Stopped(String),
}

fn stopped(reason: &str) -> Fault {
    Fault::Stopped(reason.into())
}

/// A namespace that can be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    namespace: u32,
    /// Of [`BLOCK`] bytes.
    pub blocks: u64,
    /// The disk reads that many of them at once.
    per_read: u64,
}

impl Disk {
    /// Bytes of the blocks that the disk itself uses.
    pub fn own_block(&self) -> u32 {
        self.per_read as u32 * BLOCK as u32
    }
}

/// A disk that a person agreed to change. Nothing else can be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenDisk(Disk);

impl OpenDisk {
    /// `None` if a write of [`BLOCK`] bytes would also change its neighbours.
    pub fn new(disk: Disk) -> Option<OpenDisk> {
        (disk.per_read == 1).then_some(OpenDisk(disk))
    }

    /// Whether all these blocks are on the disk and fit into the page for data.
    fn has(&self, block: u64, count: usize) -> bool {
        let end = block.checked_add(count as u64);
        (1..=AT_ONCE).contains(&count) && end.is_some_and(|end| end <= self.0.blocks)
    }
}

/// What a controller says about itself.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct About {
    pub name: String,
    pub disks: Vec<Disk>,
    /// There are disks with blocks this driver cannot read.
    pub has_others: bool,
}

/// `P` waits and returns the time after that.
pub struct Controller<R, M, P> {
    registers: R,
    admin: Queue<M>,
    disks: Queue<M>,
    data: M,
    pause: P,
}

impl<R: Memory, M: DeviceMemory, P: FnMut(Duration) -> Duration> Controller<R, M, P> {
    /// `bytes` is the size of the registers. The memory has to be zero.
    pub fn start(
        registers: R,
        bytes: usize,
        memory: [M; PAGES],
        pause: P,
    ) -> Result<(Self, About), Fault> {
        if bytes < DOORBELLS {
            return Err(stopped("has too few registers"));
        }
        let [low, high] = [CAP, CAP + 4].map(|half| registers.read::<u32>(half));
        if low == u32::MAX {
            return Err(stopped("does not answer"));
        }
        if high & cap_high::NVM_COMMANDS == 0 {
            return Err(stopped("does not know the usual commands"));
        }
        if high & cap_high::SMALLEST_PAGE != 0 {
            return Err(stopped("needs larger pages of memory"));
        }
        let entries = MOST_ENTRIES.min((low & cap_low::ENTRIES) as usize + 1);
        let stride = 4 << (high & cap_high::STRIDE);
        // Two for each of the two pairs of queues.
        if bytes < DOORBELLS + 4 * stride {
            return Err(stopped("has too few registers"));
        }
        // One unit more than promised.
        let limit = Duration::from_millis(500) * ((low >> cap_low::TIMEOUT_SHIFT) + 1);

        let [commands, answers, more_commands, more_answers, data] = memory;
        let mut controller = Controller {
            registers,
            admin: Queue::new(0, stride, entries, commands, answers),
            disks: Queue::new(1, stride, entries, more_commands, more_answers),
            data,
            pause,
        };
        let about = controller.set_up(entries as u32, limit);
        let about = about.inspect_err(|_| controller.stop())?;
        Ok((controller, about))
    }

    /// Its memory still belongs to it for a moment, so nobody else may get it.
    pub fn stop(&self) {
        let status: u32 = self.registers.read(CSTS);
        // Before that, the result would be undefined.
        if status & csts::READY != 0 {
            self.disable();
        }
    }

    fn disable(&self) {
        let settings: u32 = self.registers.read(CC);
        self.registers.write(CC, settings & !cc::ENABLE);
    }

    /// Without this, a disk counts the next loss of power as unexpected.
    pub fn announce_power_off(&mut self) {
        let settings: u32 = self.registers.read(CC);
        if settings & cc::ENABLE != 0 {
            for code in [DELETE_COMMANDS, DELETE_ANSWERS] {
                if self.manage(code, 0, [1, 0, 0]).is_err() {
                    break;
                }
            }
        }
        let settings = settings & !cc::NOTICE | cc::POWER_GOES;
        self.registers.write(CC, settings);
    }

    /// Whether the power may go now. All controllers share the `end`.
    pub fn wait_for_rest(&mut self, end: &mut Option<Duration>) -> bool {
        loop {
            let status: u32 = self.registers.read(CSTS);
            if status == u32::MAX {
                return false;
            }
            if status & csts::NOTICE == csts::AT_REST {
                return true;
            }
            let now = (self.pause)(PAUSE);
            if now >= *end.get_or_insert(now + LONGEST_REST) {
                return false;
            }
        }
    }

    fn set_up(&mut self, entries: u32, limit: Duration) -> Result<About, Fault> {
        self.reset(entries, limit)?;
        let about = self.identify()?;

        // Both counts are one less than meant.
        self.manage(SET_FEATURES, 0, [NUMBER_OF_QUEUES, 0, 0])?;
        let queue = (entries - 1) << 16 | 1;
        let answers = self.disks.answers();
        self.manage(CREATE_ANSWERS, answers, [queue, IN_ONE_PIECE, 0])?;
        let commands = self.disks.commands();
        self.manage(
            CREATE_COMMANDS,
            commands,
            [queue, 1 << 16 | IN_ONE_PIECE, 0],
        )?;
        Ok(about)
    }

    fn reset(&mut self, entries: u32, limit: Duration) -> Result<(), Fault> {
        let settings: u32 = self.registers.read(CC);
        if settings & cc::ENABLE != 0 {
            let status: u32 = self.registers.read(CSTS);
            if status & csts::FATAL == 0 {
                self.wait_until(csts::READY, limit)?;
            }
            self.disable();
        }
        self.wait_until(0, limit)?;

        let size = entries - 1;
        self.registers.write(AQA, size << 16 | size);
        for (register, address) in [(ASQ, self.admin.commands()), (ACQ, self.admin.answers())] {
            self.registers.write(register, address as u32);
            self.registers.write(register + 4, (address >> 32) as u32);
        }
        let settings = cc::ANSWERS_OF_16_BYTES | cc::COMMANDS_OF_64_BYTES;
        self.registers.write(CC, settings);
        self.registers.write(CC, settings | cc::ENABLE);
        self.wait_until(csts::READY, limit)
    }

    fn wait_until(&mut self, ready: u32, limit: Duration) -> Result<(), Fault> {
        let mut end = None;
        loop {
            let status: u32 = self.registers.read(CSTS);
            if status == u32::MAX {
                return Err(stopped("does not answer"));
            }
            if status & csts::READY == ready {
                return Ok(());
            }
            let has_failed = ready != 0 && status & csts::FATAL != 0;
            let now = (self.pause)(PAUSE);
            if has_failed || now >= *end.get_or_insert(now + limit) {
                return Err(self.stopped(if ready == 0 {
                    "does not stop"
                } else {
                    "does not start"
                }));
            }
        }
    }

    /// The numbers help to find the reason from afar.
    fn stopped(&self, reason: &str) -> Fault {
        let [settings, status] = [CC, CSTS].map(|register| self.registers.read::<u32>(register));
        Fault::Stopped(format!("{reason} ({settings:08x} {status:08x})"))
    }

    fn identify(&mut self) -> Result<About, Fault> {
        let page = self.data.bus();
        self.manage(IDENTIFY, page, [THE_CONTROLLER, 0, 0])?;
        let mut about = About {
            name: String::from_utf8_lossy(&self.data(24, 40)).trim().into(),
            ..About::default()
        };
        // Older ones do not name their kind.
        if self.data(111, 1)[0] > 1 {
            return Err(stopped("is a controller without disks"));
        }
        let shortest = self.data(512, 2);
        if shortest[0] & 0xF > 6 || shortest[1] & 0xF > 4 {
            return Err(stopped("needs longer commands"));
        }
        let namespaces: u32 = self.data.read(516);
        for namespace in 1..=namespaces.min(MOST_NAMESPACES) {
            let command = Command {
                code: IDENTIFY,
                namespace,
                data: page,
                words: [THE_NAMESPACE, 0, 0],
            };
            match self.run(false, &command) {
                Err(Fault::Refused(_)) => continue,
                result => result?,
            }
            let blocks: u64 = self.data.read(0);
            if blocks == 0 {
                continue;
            }
            match disk(namespace, blocks, &self.data(0, 384)) {
                Some(disk) if about.disks.len() < MOST_DISKS => about.disks.push(disk),
                _ => about.has_others = true,
            }
        }
        Ok(about)
    }

    /// Runs a command without which nothing works.
    fn manage(&mut self, code: u8, data: u64, words: [u32; 3]) -> Result<(), Fault> {
        let command = Command {
            code,
            namespace: 0,
            data,
            words,
        };
        self.run(false, &command).map_err(|fault| match fault {
            Fault::Refused(status) => {
                self.stopped(&format!("refuses command {code:02x} with {status:03x}"))
            }
            stopped => stopped,
        })
    }

    fn run(&mut self, is_for_disk: bool, command: &Command) -> Result<(), Fault> {
        let queue = if is_for_disk {
            &mut self.disks
        } else {
            &mut self.admin
        };
        let id = queue.send(&self.registers, command);
        let mut looks = 0;
        let mut end = None;
        let answer = loop {
            if let Some(answer) = queue.receive(&self.registers) {
                break answer;
            }
            looks += 1;
            if looks < QUICK_LOOKS {
                core::hint::spin_loop();
                continue;
            }
            let now = (self.pause)(PAUSE);
            let status: u32 = self.registers.read(CSTS);
            if status & csts::FATAL != 0 || now >= *end.get_or_insert(now + LONGEST) {
                let reason = format!("does not answer to command {:02x}", command.code);
                return Err(self.stopped(&reason));
            }
        };
        if answer.id != id {
            return Err(self.stopped("answers to another command"));
        }
        match answer.status {
            0 => Ok(()),
            status => Err(Fault::Refused(status)),
        }
    }

    /// Reads [`BLOCK`] bytes. The block has to be on the disk.
    pub fn read(&mut self, disk: &Disk, block: u64) -> Result<Vec<u8>, Fault> {
        assert!(block < disk.blocks);
        let start = block / disk.per_read;
        let command = Command {
            code: READ,
            namespace: disk.namespace,
            data: self.data.bus(),
            // The count is one less than meant.
            words: [start as u32, (start >> 32) as u32, 0],
        };
        self.run(true, &command)?;
        Ok(self.data((block % disk.per_read) as usize * BLOCK, BLOCK))
    }

    /// Reads up to [`AT_ONCE`] blocks in a row.
    pub fn read_row(
        &mut self,
        disk: &OpenDisk,
        block: u64,
        count: usize,
    ) -> Result<Vec<u8>, Fault> {
        assert!(disk.has(block, count));
        self.run_row(READ, disk, block, count)?;
        Ok(self.data(0, count * BLOCK))
    }

    /// Writes up to [`AT_ONCE`] blocks in a row. The disk may keep them in its
    /// own memory until the next flush.
    pub fn write_row(&mut self, disk: &OpenDisk, block: u64, data: &[u8]) -> Result<(), Fault> {
        let (rows, rest) = data.as_chunks::<BLOCK>();
        assert!(rest.is_empty() && disk.has(block, rows.len()));
        let (words, _) = data.as_chunks();
        for (index, word) in words.iter().enumerate() {
            self.data.write(index * 8, u64::from_le_bytes(*word));
        }
        self.run_row(WRITE, disk, block, rows.len())
    }

    /// Afterwards, everything written so far survives a loss of power.
    pub fn flush(&mut self, disk: &OpenDisk) -> Result<(), Fault> {
        let command = Command {
            code: FLUSH,
            namespace: disk.0.namespace,
            data: 0,
            words: [0; 3],
        };
        self.run(true, &command)
    }

    fn run_row(
        &mut self,
        code: u8,
        disk: &OpenDisk,
        block: u64,
        count: usize,
    ) -> Result<(), Fault> {
        let command = Command {
            code,
            namespace: disk.0.namespace,
            data: self.data.bus(),
            words: [block as u32, (block >> 32) as u32, count as u32 - 1],
        };
        self.run(true, &command)
    }

    fn data(&self, start: usize, bytes: usize) -> Vec<u8> {
        let places = start..start + bytes;
        places.map(|place| self.data.read(place)).collect()
    }
}

/// `None` if the disk uses blocks this driver cannot read.
fn disk(namespace: u32, blocks: u64, about: &[u8]) -> Option<Disk> {
    let (last_format, chosen) = (about[25], about[26]);
    let mut format = usize::from(chosen & 0xF);
    if last_format > 15 {
        format |= usize::from(chosen >> 5 & 3) << 4;
    }
    let format = &about[128 + format * 4..][..4];
    let has_extra_bytes = format[..2] != [0, 0];
    // From 512 bytes to a page, as a power of two.
    if has_extra_bytes || !(9..=12).contains(&format[2]) {
        return None;
    }
    let per_read = 1 << (format[2] - 9);
    Some(Disk {
        namespace,
        blocks: blocks.checked_mul(per_read)?,
        per_read,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Behavior, Fake, Namespace, content};

    #[test]
    fn a_disk_can_be_read() {
        for shift in [9, 12] {
            let namespace = Namespace {
                shift,
                ..Namespace::default()
            };
            let fake = Fake::new(Behavior {
                namespaces: vec![namespace],
                ..Behavior::default()
            });
            let (mut controller, about) = fake.start().unwrap();
            assert_eq!(about.name, "Fast Disk 1");
            assert!(about.disks.len() == 1 && !about.has_others);
            let disk = &about.disks[0];
            assert_eq!(disk.blocks, 1000 << (shift - 9));
            // Enough for several rounds of the queue.
            for block in (0..40).chain([disk.blocks - 1]) {
                assert_eq!(controller.read(disk, block), Ok(content(1, block)));
            }
        }
    }

    #[test]
    fn only_these_commands_are_ever_sent() {
        let fake = Fake::new(Behavior::default());
        let (mut controller, about) = fake.start().unwrap();
        controller.read(&about.disks[0], 7).unwrap();
        let expected = [
            (0, IDENTIFY),
            (0, IDENTIFY),
            (0, SET_FEATURES),
            (0, CREATE_ANSWERS),
            (0, CREATE_COMMANDS),
            (1, READ),
        ];
        assert_eq!(*fake.commands.borrow(), expected);

        fake.commands.borrow_mut().clear();
        controller.announce_power_off();
        assert!(controller.wait_for_rest(&mut None));
        let expected = [(0, DELETE_COMMANDS), (0, DELETE_ANSWERS)];
        assert_eq!(*fake.commands.borrow(), expected);
    }

    #[test]
    fn only_an_opened_disk_gets_two_more_commands() {
        let two = Behavior {
            namespaces: vec![Namespace::default(); 2],
            ..Behavior::default()
        };
        let fake = Fake::new(two);
        let (mut controller, about) = fake.start().unwrap();
        fake.commands.borrow_mut().clear();
        let disk = OpenDisk::new(about.disks[1].clone()).unwrap();
        let data: Vec<u8> = (0..AT_ONCE * BLOCK).map(|byte| (byte / 3) as u8).collect();
        controller.write_row(&disk, 992, &data).unwrap();
        controller.write_row(&disk, 5, &data[..BLOCK]).unwrap();
        controller.flush(&disk).unwrap();
        let expected = [(1, WRITE), (1, WRITE), (1, FLUSH)];
        assert_eq!(*fake.commands.borrow(), expected);

        assert_eq!(controller.read_row(&disk, 992, AT_ONCE), Ok(data.clone()));
        assert_eq!(controller.read(&disk.0, 5), Ok(data[..BLOCK].to_vec()));
        for block in [0, 4, 6, 991] {
            assert_eq!(controller.read(&disk.0, block), Ok(content(2, block)));
        }
        for block in [5, 992, 999] {
            let other = controller.read(&about.disks[0], block);
            assert_eq!(other, Ok(content(1, block)));
        }
    }

    #[test]
    fn a_disk_with_larger_blocks_cannot_be_opened() {
        for shift in 10..=12 {
            let namespace = Namespace {
                shift,
                ..Namespace::default()
            };
            let fake = Fake::new(Behavior {
                namespaces: vec![namespace],
                ..Behavior::default()
            });
            let (_, about) = fake.start().unwrap();
            assert_eq!(about.disks[0].own_block(), 1 << shift);
            assert_eq!(OpenDisk::new(about.disks[0].clone()), None);
        }
    }

    #[test]
    fn nothing_outside_of_an_opened_disk_is_reached() {
        let fake = Fake::new(Behavior::default());
        let (_, about) = fake.start().unwrap();
        let disk = OpenDisk::new(about.disks[0].clone()).unwrap();
        for (block, count) in [(0, 1), (999, 1), (992, 8)] {
            assert!(disk.has(block, count), "{block} {count}");
        }
        for (block, count) in [(0, 0), (0, 9), (1000, 1), (993, 8), (u64::MAX, 1)] {
            assert!(!disk.has(block, count), "{block} {count}");
        }
    }

    #[test]
    fn a_disk_that_finds_no_rest_does_not_stop_the_pc() {
        let fake = Fake::new(Behavior::default());
        let (mut controller, _) = fake.start().unwrap();
        fake.is_silent.set(true);
        controller.announce_power_off();
        assert!(!controller.wait_for_rest(&mut None));
        assert!(fake.time() < 2 * LONGEST_REST);

        fake.commands.borrow_mut().clear();
        controller.stop();
        controller.announce_power_off();
        assert_eq!(*fake.commands.borrow(), []);
    }

    #[test]
    fn a_running_controller_is_reset_first() {
        for status in [csts::READY, 0, csts::FATAL, csts::FATAL | csts::READY] {
            let fake = Fake::new(Behavior::default());
            fake.runs_already(status);
            assert!(fake.start().is_ok(), "{status}");
            assert!(fake.was_reset());
        }
    }

    #[test]
    fn queues_and_doorbells_follow_the_controller() {
        let fake = Fake::new(Behavior {
            entries: 3,
            stride: 2,
            ..Behavior::default()
        });
        let (mut controller, about) = fake.start().unwrap();
        for block in 0..10 {
            assert!(controller.read(&about.disks[0], block).is_ok());
        }
        assert_eq!(fake.get(AQA), 2 << 16 | 2);
    }

    #[test]
    fn unusable_controllers_say_why() {
        let reason = |behavior| match Fake::new(behavior).start() {
            Err(Fault::Stopped(reason)) => reason,
            _ => panic!("it started"),
        };
        let normal = Behavior::default;
        for (bytes, stride) in [(16, 0), (0x1000, 0), (0x1010, 1), (0x2000, 15)] {
            let behavior = Behavior {
                bytes,
                stride,
                ..normal()
            };
            assert_eq!(reason(behavior), "has too few registers");
        }
        assert_eq!(
            reason(Behavior {
                is_gone: true,
                ..normal()
            }),
            "does not answer"
        );
        assert_eq!(
            reason(Behavior {
                knows_nvm: false,
                ..normal()
            }),
            "does not know the usual commands"
        );
        assert_eq!(
            reason(Behavior {
                smallest_page: 1,
                ..normal()
            }),
            "needs larger pages of memory"
        );
        assert_eq!(
            reason(Behavior {
                kind: 2,
                ..normal()
            }),
            "is a controller without disks"
        );
        assert_eq!(
            reason(Behavior {
                command_size: 7,
                ..normal()
            }),
            "needs longer commands"
        );
        assert_eq!(
            reason(Behavior {
                starts: false,
                ..normal()
            }),
            "does not start (00460001 00000000)"
        );
        assert_eq!(
            reason(Behavior {
                refuses: Some((SET_FEATURES, 0x002)),
                ..normal()
            }),
            "refuses command 09 with 002 (00460001 00000001)"
        );
    }

    #[test]
    fn a_failed_start_ends_with_a_controller_at_rest() {
        let fake = Fake::new(Behavior {
            refuses: Some((CREATE_COMMANDS, 1)),
            ..Behavior::default()
        });
        assert!(fake.start().is_err());
        assert_eq!(fake.get(CC) & cc::ENABLE, 0);
    }

    #[test]
    fn a_bad_block_does_not_stop_the_disk() {
        let fake = Fake::new(Behavior::default());
        let (mut controller, about) = fake.start().unwrap();
        fake.bad_block.set(Some(5));
        let disk = &about.disks[0];
        assert_eq!(controller.read(disk, 5), Err(Fault::Refused(0x281)));
        assert_eq!(controller.read(disk, 6), Ok(content(1, 6)));
    }

    #[test]
    fn a_controller_that_stops_is_noticed() {
        let start = || {
            let fake = Fake::new(Behavior::default());
            let (controller, about) = fake.start().unwrap();
            (fake, controller, about)
        };
        let is_stopped = |result| matches!(result, Err(Fault::Stopped(_)));

        let (fake, mut controller, about) = start();
        fake.is_silent.set(true);
        assert!(is_stopped(controller.read(&about.disks[0], 1)));
        assert!(fake.time() >= LONGEST);

        let (fake, mut controller, about) = start();
        fake.is_silent.set(true);
        fake.ram.write(CSTS, csts::FATAL | csts::READY);
        assert!(is_stopped(controller.read(&about.disks[0], 1)));
        assert!(fake.time() < LONGEST);

        let (fake, mut controller, about) = start();
        fake.answers_wrong.set(true);
        assert!(is_stopped(controller.read(&about.disks[0], 1)));
    }

    #[test]
    fn only_disks_with_known_blocks_are_used() {
        let normal = Namespace::default;
        let fake = Fake::new(Behavior {
            namespaces: vec![
                Namespace {
                    blocks: 0,
                    ..normal()
                },
                Namespace {
                    extra_bytes: 8,
                    ..normal()
                },
                Namespace {
                    shift: 13,
                    ..normal()
                },
                Namespace {
                    shift: 0,
                    ..normal()
                },
                Namespace {
                    blocks: u64::MAX,
                    shift: 12,
                    ..normal()
                },
                Namespace {
                    is_refused: true,
                    ..normal()
                },
                Namespace {
                    format: 40,
                    ..normal()
                },
            ],
            ..Behavior::default()
        });
        let (mut controller, about) = fake.start().unwrap();
        assert!(about.has_others);
        assert_eq!(about.disks.len(), 1);
        let result = controller.read(&about.disks[0], 3);
        assert_eq!(result, Ok(content(7, 3)));

        let many = vec![normal(); 300];
        let fake = Fake::new(Behavior {
            namespaces: many,
            ..Behavior::default()
        });
        let (_, about) = fake.start().unwrap();
        assert_eq!((about.disks.len(), about.has_others), (MOST_DISKS, true));
    }

    #[test]
    fn the_driver_is_for_the_class_of_nvme() {
        assert!(include_str!("../driver.toml").contains("class = \"010802\""));
    }
}
