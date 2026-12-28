//! Finds keys on a stick that the disk inside the PC does not have. Nobody can
//! put them there with another PC.

use alloc::vec::Vec;
use evolos_protocol::{KEY_FILE, MAX_KEY_FILE};

use crate::{
    fat::{Disk, read_file},
    partitions::Partition,
};

/// Every file of KeePassXC begins with it. Source: KeePass, "KDBX File Format
/// Specification".
const MARK: [u8; 8] = [0x03, 0xD9, 0xA2, 0x9A, 0x67, 0xFB, 0x4B, 0xB5];

#[derive(Default)]
pub struct OtherKeys {
    /// The disk that came last, and its keys.
    found: Option<(u32, Vec<u8>)>,
    /// What the user of this service heard last.
    told: Option<u32>,
}

pub fn find(disk: &mut impl Disk, partitions: &[Partition]) -> Option<Vec<u8>> {
    let mut starts: Vec<u64> = partitions.iter().map(|it| it.start).collect();
    if starts.is_empty() {
        starts.push(0);
    }
    let mut files = starts
        .into_iter()
        .filter_map(|start| read_file(disk, start, KEY_FILE, MAX_KEY_FILE)?.ok());
    files.find(|content| content.starts_with(&MARK))
}

impl OtherKeys {
    pub fn found(&mut self, disk: u32, keys: Option<Vec<u8>>) {
        if let Some(keys) = keys {
            self.found = Some((disk, keys));
        }
    }

    pub fn remove(&mut self, disk: u32) {
        self.found.take_if(|(number, _)| *number == disk);
    }

    /// Somebody new wants to know.
    pub fn forget(&mut self) {
        self.told = None;
    }

    /// The disk to tell about, if that is new. `own` is `None` while the keys
    /// inside are not known.
    pub fn compare(&mut self, own: Option<&[u8]>, is_inside: bool) -> Option<Option<u32>> {
        let found = self.found.as_ref().filter(|_| is_inside);
        let other = match (found, own) {
            (None, _) => None,
            (Some(_), None) => return None,
            (Some((disk, keys)), Some(own)) => (keys != own).then_some(*disk),
        };
        (core::mem::replace(&mut self.told, other) != other).then_some(other)
    }

    /// The keys of a disk that a person was told about.
    pub fn content(&self, disk: u32) -> Option<Vec<u8>> {
        let (number, keys) = self.found.as_ref()?;
        (*number == disk && self.told == Some(disk)).then(|| keys.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Disks, Storage,
        fat::tests::{START, Stick, add_keys},
        file::tests::new_stick,
        models::tests::{BLOCKS, FILES, in_pieces, volume},
        partitions::tests::{EFI, with_gpt},
    };
    use alloc::{collections::BTreeMap, vec};
    use core::time::Duration;
    use evolos_protocol::{BlockEvent, InnerDisk, SettingsEvent, SettingsRequest};

    const INNER: u32 = 1;

    fn file(bytes: usize) -> Vec<u8> {
        let mut file = MARK.to_vec();
        file.resize(bytes, 5);
        file
    }

    fn stick(content: &[u8]) -> Stick {
        let mut stick = new_stick();
        add_keys(&mut stick, content);
        // The table of partitions is as in the other one.
        stick.blocks.insert(0, volume(in_pieces).blocks[&0].clone());
        stick
    }

    #[derive(Default)]
    struct Pc {
        disks: BTreeMap<u32, Stick>,
        storage: Storage,
        time: Duration,
    }

    impl Disks for BTreeMap<u32, Stick> {
        type Disk<'a> = &'a mut Stick;

        fn disk(&mut self, number: u32, _: u64) -> &mut Stick {
            self.get_mut(&number).unwrap()
        }
    }

    impl Pc {
        fn new(inner: Stick) -> Self {
            let mut pc = Pc::default();
            pc.storage.user_connected();
            pc.storage.files(Some(FILES));
            pc.plug(INNER, inner);
            pc
        }

        fn plug(&mut self, disk: u32, stick: Stick) {
            self.disks.insert(disk, stick);
            self.storage.disk(BlockEvent::Disk {
                disk,
                blocks: BLOCKS,
                name: "disk".into(),
                read_only: false,
                inside: (disk == INNER).then_some(InnerDisk {
                    number: 7,
                    block: 512,
                }),
            });
        }

        fn copy(&mut self, disk: u32) {
            let request = SettingsRequest::CopyKeys { disk };
            self.storage.request(request, self.time);
        }

        /// What the person hears about keys until nothing is left to do.
        fn heard(&mut self) -> Vec<SettingsEvent> {
            let mut heard = vec![];
            for _ in 0..3000 {
                self.time += Duration::from_secs(1);
                self.storage.work(&mut self.disks, self.time);
                self.storage.look_around(&mut self.disks, self.time);
                heard.extend(self.storage.take_events());
                let (disks, time) = (&mut self.disks, self.time);
                self.storage.work_on_models(disks, time, true);
            }
            heard.retain(|event| {
                matches!(
                    event,
                    SettingsEvent::OtherKeys(_) | SettingsEvent::KeysCopied(_)
                )
            });
            heard
        }
    }

    fn other(disk: u32) -> [SettingsEvent; 1] {
        [SettingsEvent::OtherKeys(Some(disk))]
    }

    const OVER: SettingsEvent = SettingsEvent::OtherKeys(None);

    #[test]
    fn a_person_can_take_the_keys_of_a_stick() {
        let mut pc = Pc::new(volume(in_pieces));
        assert_eq!(pc.heard(), []);
        let (old, new) = (file(3000), file(MAX_KEY_FILE / 2));
        for (disk, keys) in [(2, &old), (3, &new), (4, &old)] {
            pc.plug(disk, stick(keys));
            assert_eq!(pc.heard(), other(disk));
            pc.copy(disk);
            assert_eq!(pc.heard(), [SettingsEvent::KeysCopied(true), OVER]);
            let inner = pc.disks.get_mut(&INNER).unwrap();
            let found = read_file(inner, START, KEY_FILE, MAX_KEY_FILE);
            assert!(found.is_some_and(|found| found.ok().as_ref() == Some(keys)));
            assert_eq!(pc.disks[&disk].writes, 0);
            pc.storage.disk(BlockEvent::Gone { disk });
        }
        pc.plug(5, stick(&old));
        assert_eq!(pc.heard(), [], "they are the same");
    }

    #[test]
    fn only_what_a_person_was_told_is_copied() {
        let mut pc = Pc::new(volume(in_pieces));
        pc.copy(2);
        assert_eq!(pc.heard(), [SettingsEvent::KeysCopied(false)]);
        pc.plug(2, stick(&file(600)));
        assert_eq!(pc.heard(), other(2));
        pc.storage.user_connected();
        assert_eq!(pc.heard(), other(2), "somebody new");
        pc.copy(3);
        assert_eq!(pc.heard(), [SettingsEvent::KeysCopied(false)]);
        pc.storage.disk(BlockEvent::Gone { disk: 2 });
        pc.copy(2);
        assert_eq!(pc.heard(), [SettingsEvent::KeysCopied(false), OVER]);

        // The stick is gone after the yes. Its keys are known already.
        pc.plug(4, stick(&file(700)));
        assert_eq!(pc.heard(), other(4));
        pc.copy(4);
        pc.storage.disk(BlockEvent::Gone { disk: 4 });
        assert_eq!(pc.heard(), [OVER, SettingsEvent::KeysCopied(true)]);
    }

    #[test]
    fn other_files_and_places_are_no_offer() {
        let mut pc = Pc::new(stick(&file(600)));
        assert_eq!(pc.heard(), []);
        let large = file(MAX_KEY_FILE + 1);
        for (disk, content) in [(2, &b"a text"[..]), (3, &[]), (4, &large), (5, &file(600))] {
            pc.plug(disk, stick(content));
        }
        pc.plug(6, new_stick());
        pc.plug(7, with_gpt(1, 128, &[(EFI, START, START + 9)]));
        assert_eq!(pc.heard(), []);

        // It has no room for a table of clusters that fits, so nothing is written.
        pc.plug(8, stick(&file(601)));
        assert_eq!(pc.heard(), other(8));
        pc.copy(8);
        assert_eq!(pc.heard(), [SettingsEvent::KeysCopied(false)]);
        assert_eq!(pc.disks[&INNER].writes, 0);

        // EvolOS runs from a stick, which any PC can change.
        let mut pc = Pc::default();
        pc.storage.user_connected();
        pc.storage.files(Some(FILES));
        pc.plug(2, stick(&file(600)));
        assert_eq!(pc.heard(), []);
        pc.plug(3, stick(&file(700)));
        assert_eq!(pc.heard(), []);
    }
}
