//! Hands the cell `devices` the signed firmware for microcontrollers, one block
//! after the other. The files are never written, and not checked here.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_device::package::file_name;
use evolos_protocol::{BLOCK, DeviceListEvent};

use crate::{
    Attempt, Watched,
    fat::{Disk, Place, find},
};

#[derive(Default)]
pub struct FirmwareFiles {
    /// The chip and the byte from which on it is wanted.
    asked: Option<(String, u32, Attempt)>,
    /// Where the last file is, so that it is not looked for with every block.
    open: Option<(String, Place)>,
    event: Option<DeviceListEvent>,
}

impl FirmwareFiles {
    /// Another user or another stick.
    pub fn forget(&mut self) {
        self.open = None;
        self.event = None;
    }

    pub fn request(&mut self, chip: String, start: u32) {
        self.asked = Some((chip, start, Attempt::default()));
    }

    pub fn due(&self) -> Option<Duration> {
        self.asked.as_ref().map(|(_, _, attempt)| attempt.due)
    }

    pub fn take_event(&mut self) -> Option<DeviceListEvent> {
        self.event.take()
    }

    pub fn no_stick(&mut self) {
        if let Some((chip, start, _)) = self.asked.take() {
            self.answer(chip, start, 0, Vec::new());
        }
    }

    /// The volume with the files begins at the block `volume`.
    pub fn work(&mut self, disk: impl Disk, volume: u64, now: Duration) {
        let Some((chip, start, attempt)) = self.asked.take_if(|(_, _, attempt)| attempt.due <= now)
        else {
            return;
        };
        let mut disk = Watched {
            disk,
            has_failed: false,
        };
        let part = self.read(&mut disk, volume, &chip, start);
        if disk.has_failed {
            self.open = None;
            if let Some(attempt) = attempt.next(now) {
                self.asked = Some((chip, start, attempt));
                return;
            }
        }
        let (length, data) = part.unwrap_or_default();
        self.answer(chip, start, length, data);
    }

    fn read(
        &mut self,
        disk: &mut impl Disk,
        volume: u64,
        chip: &str,
        start: u32,
    ) -> Option<(u32, Vec<u8>)> {
        if self.open.as_ref().is_none_or(|(open, _)| open != chip) {
            let place = find(disk, volume, &["EVOLOS"], &file_name(chip)?)?;
            self.open = Some((chip.into(), place));
        }
        let (_, place) = self.open.as_ref()?;
        let start = start as usize;
        let block = place.block(start / BLOCK)?;
        let mut data = disk.read(block)?;
        data.truncate(place.bytes as usize - start / BLOCK * BLOCK);
        let data = data.get(start % BLOCK..)?;
        if data.is_empty() {
            return None;
        }
        Some((place.bytes, data.into()))
    }

    fn answer(&mut self, chip: String, start: u32, length: u32, data: Vec<u8>) {
        self.event = Some(DeviceListEvent::Firmware {
            chip,
            start,
            length,
            data,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fat::tests::{START, Stick, add_firmware, stick};

    const NOW: Duration = Duration::from_secs(100);

    fn ask(files: &mut FirmwareFiles, stick: &mut Stick, chip: &str, start: u32) -> (u32, Vec<u8>) {
        files.request(chip.into(), start);
        files.work(&mut *stick, START, NOW);
        read(files, chip, start)
    }

    fn read(files: &mut FirmwareFiles, chip: &str, start: u32) -> (u32, Vec<u8>) {
        match files.take_event() {
            Some(DeviceListEvent::Firmware {
                chip: of,
                start: at,
                length,
                data,
            }) => {
                assert_eq!((of.as_str(), at), (chip, start));
                (length, data)
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_file_comes_block_by_block() {
        let content: Vec<u8> = (0..3000_u32).map(|number| (number / 7) as u8).collect();
        let mut stick = stick(100);
        add_firmware(&mut stick, &content);
        let mut files = FirmwareFiles::default();
        let mut all = Vec::new();
        while all.len() < content.len() {
            let (length, data) = ask(&mut files, &mut stick, "ESP32-C3", all.len() as u32);
            assert_eq!(length, 3000);
            assert!((1..=BLOCK).contains(&data.len()));
            all.extend(data);
        }
        assert_eq!(all, content);
        let from_the_middle = ask(&mut files, &mut stick, "ESP32-C3", 700);
        assert_eq!(from_the_middle, (3000, content[700..1024].to_vec()));
        for (chip, start) in [("ESP32-C3", 3000), ("ESP32", 0), ("../KEYS", 0), ("", 0)] {
            let nothing = ask(&mut files, &mut stick, chip, start);
            assert_eq!(nothing, (0, vec![]), "{chip}");
        }
        assert_eq!(stick.writes, 0);
    }

    #[test]
    fn a_stick_that_fails_gets_another_try() {
        let mut stick = stick(100);
        add_firmware(&mut stick, &[5; 100]);
        let mut files = FirmwareFiles::default();
        stick.fails_after = Some(2);
        files.request("ESP32-C3".into(), 0);
        files.work(&mut stick, START, NOW);
        assert_eq!(files.take_event(), None);
        let due = files.due().unwrap();
        assert!(due > NOW);
        stick.fails_after = None;
        files.work(&mut stick, START, due);
        assert_eq!(read(&mut files, "ESP32-C3", 0), (100, vec![5; 100]));
        assert_eq!(files.due(), None);
    }

    #[test]
    fn without_a_stick_there_is_no_file() {
        let mut files = FirmwareFiles::default();
        files.no_stick();
        assert_eq!(files.take_event(), None, "nobody asked");
        files.request("ESP32".into(), 512);
        files.no_stick();
        assert_eq!(read(&mut files, "ESP32", 512), (0, vec![]));
    }
}
