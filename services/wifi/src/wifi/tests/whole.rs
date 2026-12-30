//! From the order to restart a PC from far away to being in its Wi-Fi again: the real
//! waiting of the manager, the cells `wifi`, `keys` and `storage`, a stick in memory
//! and the made-up access point. No chat has a part in it, so one that hangs cannot
//! stop it. Nobody ever opens the keys, because nobody is there.

use super::*;
use argon2::Block;
use evolos_keys::{Keys, kdbx::Memory};
use evolos_manager::restart::FromAfar;
use evolos_protocol::{BLOCK, BlockEvent, SavedFiles, ToManager};
use evolos_saved::{FOLDER, Id, Layout, RESTART, Record, SETTINGS};
use evolos_storage::{Disks, Storage, fat::Disk};
use std::collections::BTreeMap;

const ID: Id = [7; 16];
const FIRST: u64 = 2048;
const RESERVED: u64 = 32;
const TABLE: u64 = 1040;
/// Blocks in one cluster.
const MANY: usize = 64;

/// Blocks that nobody wrote are zero.
#[derive(Clone, Default)]
struct Stick {
    blocks: BTreeMap<u64, Vec<u8>>,
    is_broken: bool,
}

impl Disk for &mut Stick {
    fn read(&mut self, block: u64) -> Option<Vec<u8>> {
        Some(self.blocks.get(&block).cloned().unwrap_or(vec![0; BLOCK]))
    }

    fn write(&mut self, block: u64, data: &[u8]) -> Option<()> {
        (!self.is_broken).then(|| self.put(block, 0, data))
    }

    fn flush(&mut self) -> Option<()> {
        Some(())
    }
}

impl Disks for Stick {
    type Disk<'a> = &'a mut Stick;

    fn disk(&mut self, _: u32, _: u64) -> &mut Stick {
        self
    }
}

impl Stick {
    /// With the two files that matter here, as the boot part creates them.
    fn new() -> Stick {
        let mut stick = Stick::default();
        let head: [(usize, &[u8]); 7] = [
            (11, &(BLOCK as u16).to_le_bytes()),
            (13, &[MANY as u8]),
            (14, &(RESERVED as u16).to_le_bytes()),
            (16, &[2]),
            (32, &(130_000 * MANY as u32).to_le_bytes()),
            (36, &(TABLE as u32).to_le_bytes()),
            (44, &2_u32.to_le_bytes()),
        ];
        for (place, bytes) in head {
            stick.put(FIRST, place, bytes);
        }
        stick.put(FIRST, 510, &[0x55, 0xAA]);
        const IS_FOLDER: u8 = 0x10;
        let saved = format!("{FOLDER:<11}");
        stick.entry(2, 0, "EVOLOS     ", IS_FOLDER, (3, 0));
        stick.entry(3, 0, &saved, IS_FOLDER, (4, 0));
        (2..5).for_each(|folder| stick.chain(folder, 1));
        stick.file(0, "SETTINGSDAT", 10, SETTINGS);
        stick.file(1, "RESTART DAT", 100, RESTART);
        stick
    }

    fn file(&mut self, place: usize, name: &str, cluster: u32, layout: Layout) {
        let bytes = layout.bytes();
        self.entry(4, place, name, 0x20, (cluster, bytes as u32));
        self.chain(cluster, bytes.div_ceil(MANY * BLOCK) as u32);
        let empty = Record {
            id: ID,
            counter: 1,
            content: vec![],
        };
        self.put(block_of(cluster), 0, &empty.write(layout.most).unwrap());
    }

    fn entry(&mut self, folder: u32, place: usize, name: &str, kind: u8, to: (u32, u32)) {
        let mut entry = [0; 32];
        entry[..11].copy_from_slice(name.as_bytes());
        entry[11] = kind;
        entry[26..28].copy_from_slice(&(to.0 as u16).to_le_bytes());
        entry[28..].copy_from_slice(&to.1.to_le_bytes());
        self.put(block_of(folder), place * 32, &entry);
    }

    fn chain(&mut self, first: u32, count: u32) {
        for cluster in first..first + count {
            let is_last = cluster + 1 == first + count;
            let next = if is_last { 0x0FFF_FFFF } else { cluster + 1 };
            let place = cluster as usize * 4;
            let block = FIRST + RESERVED + (place / BLOCK) as u64;
            self.put(block, place % BLOCK, &u32::to_le_bytes(next));
        }
    }

    fn put(&mut self, block: u64, place: usize, bytes: &[u8]) {
        let data = self.blocks.entry(block).or_insert(vec![0; BLOCK]);
        data[place..place + bytes.len()].copy_from_slice(bytes);
    }

    fn has_password(&self) -> bool {
        let mut blocks = self.blocks.values();
        let password = PASSWORD.as_bytes();
        blocks.any(|block| block.windows(password.len()).any(|part| part == password))
    }
}

fn block_of(cluster: u32) -> u64 {
    FIRST + RESERVED + 2 * TABLE + u64::from(cluster - 2) * MANY as u64
}

/// Opening the file with the keys would need some.
struct NoMemory;

impl Memory for NoMemory {
    fn blocks(&mut self, _: usize) -> Option<&mut [Block]> {
        None
    }
}

/// From one start to the next.
struct Pc {
    room: Room,
    keys: Keys<NoMemory>,
    storage: Storage,
    stick: Stick,
    from_afar: FromAfar,
    is_over: bool,
}

impl Pc {
    fn start(stick: Stick, login: Option<Login>, is_on_trial: bool) -> Pc {
        let mut pc = Pc {
            room: Room::new(login),
            keys: Keys::new(NoMemory, |_| false),
            storage: Storage::default(),
            stick,
            from_afar: FromAfar::default(),
            is_over: false,
        };
        pc.storage.trial(is_on_trial);
        pc.storage.files(Some(SavedFiles {
            id: ID,
            start: FIRST,
            partition: None,
        }));
        pc.storage.keys_connected();
        pc.storage.disk(BlockEvent::Disk {
            disk: 1,
            blocks: 1 << 30,
            name: "stick".into(),
            read_only: false,
            inside: None,
        });
        pc.tell_keys(evolos_keys::Input::StorageConnected);
        pc.tell_keys(evolos_keys::Input::WifiConnected);
        pc.pass(5);
        pc
    }

    /// The same PC with the same access point.
    fn next(self, is_on_trial: bool) -> Pc {
        Pc::start(self.stick, self.room.air.login, is_on_trial)
    }

    fn tell_keys(&mut self, input: evolos_keys::Input) {
        for output in self.keys.handle(input) {
            match output {
                evolos_keys::Output::Wifi(event) => self.room.tell(Input::Keys(event)),
                evolos_keys::Output::Storage(request) => self.storage.key_request(request),
                _ => {}
            }
        }
    }

    fn settle(&mut self) {
        for login in core::mem::take(&mut self.room.for_restart) {
            let request = WifiKeysRequest::ForRestart(login);
            self.tell_keys(evolos_keys::Input::Wifi(request));
        }
        self.storage.work(&mut self.stick, self.room.now);
        for event in self.storage.take_key_events() {
            self.tell_keys(evolos_keys::Input::File(event));
        }
        if self.storage.take_found().contains(&ToManager::WifiKept) {
            self.is_over |= self.from_afar.go_on();
        }
        self.is_over |= self.from_afar.is_late(self.room.now);
    }

    fn pass(&mut self, seconds: u64) {
        for _ in 0..seconds * 4 {
            self.settle();
            if self.is_over {
                return;
            }
            let end = self.room.now + Duration::from_millis(250);
            self.room.pass(0);
            self.room.now = end;
            self.room.settle();
        }
    }

    /// Until the power goes.
    fn restart_from_afar(&mut self) {
        self.from_afar.order(self.room.now);
        self.room.tell(Input::BeforeRestart);
        self.pass(60);
        assert!(self.is_over, "nothing stops it");
    }

    fn is_joined(&self) -> bool {
        self.room.air.is_open && matches!(self.room.state(), WifiState::Joined { .. })
    }

    /// A person typed the password at this PC.
    fn in_wifi(login: Login) -> Pc {
        let mut pc = Pc::start(Stick::new(), Some(login), false);
        assert!(!pc.is_joined());
        pc.room.join_with(PASSWORD);
        pc.pass(1);
        assert!(pc.is_joined() && !pc.stick.has_password());
        pc
    }
}

#[test]
fn a_restart_from_far_away_leads_back_into_the_wifi() {
    for login in [Login::Password, Login::Sae] {
        let mut pc = Pc::in_wifi(login);
        // Each one again, without a person in between.
        for _ in 0..3 {
            pc.restart_from_afar();
            assert!(pc.stick.has_password());
            pc = pc.next(false);
            assert!(pc.is_joined());
            assert!(!pc.stick.has_password(), "it is used up");
        }
        // Now the power goes, or a person restarts it.
        let pc = pc.next(false);
        assert!(!pc.is_joined() && !pc.stick.has_password());
    }
}

/// Connected or not, the first start uses it up.
#[test]
fn a_start_without_the_wifi_uses_it_up_as_well() {
    let mut pc = Pc::in_wifi(Login::Password);
    pc.restart_from_afar();
    // The access point is another one meanwhile.
    let pc = Pc::start(pc.stick, None, false);
    assert!(!pc.is_joined() && !pc.stick.has_password());
    assert!(!Pc::start(pc.stick, Some(Login::Password), false).is_joined());
}

#[test]
fn an_update_from_far_away_leads_back_with_both_versions() {
    let mut pc = Pc::in_wifi(Login::Sae);
    pc.restart_from_afar();
    let new = pc.next(true);
    assert!(new.is_joined() && new.stick.has_password());

    // It does not work, and the version before it starts again by itself.
    let old = Pc::start(new.stick.clone(), Some(Login::Sae), false);
    assert!(old.is_joined() && !old.stick.has_password());

    let mut new = new;
    new.storage.trial(false);
    new.pass(1);
    assert!(new.is_joined() && !new.stick.has_password(), "it works");
    assert!(!new.next(false).is_joined());
}

#[test]
fn a_stick_that_takes_nothing_stops_no_restart() {
    let mut pc = Pc::in_wifi(Login::Password);
    pc.stick.is_broken = true;
    let before = pc.room.now;
    pc.restart_from_afar();
    assert!(pc.room.now - before <= Duration::from_secs(11));
    pc.stick.is_broken = false;
    assert!(!pc.stick.has_password());
    assert!(!pc.next(false).is_joined());
}

/// Then each start would find the password, also one after a power cut.
#[test]
fn a_stick_that_keeps_the_password_forever_lets_nobody_in() {
    let mut pc = Pc::in_wifi(Login::Password);
    pc.restart_from_afar();
    pc.stick.is_broken = true;
    for _ in 0..2 {
        pc = pc.next(false);
        assert!(pc.stick.has_password() && !pc.is_joined());
    }
    // It was only for a moment.
    pc.stick.is_broken = false;
    pc.pass(120);
    assert!(pc.is_joined() && !pc.stick.has_password());
}

#[test]
fn nothing_is_written_that_the_next_start_does_not_need() {
    let mut pc = Pc::start(Stick::new(), None, false);
    pc.room.join(WifiKey::Nothing);
    assert!(pc.is_joined());
    let before = pc.stick.blocks.clone();
    pc.restart_from_afar();
    assert!(pc.stick.blocks == before, "an open network has none");
    assert!(!pc.next(false).is_joined(), "it needs a new yes");
}
