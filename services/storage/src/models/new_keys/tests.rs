use super::*;
use crate::{
    fat::tests::{Stick, long_name_of_windows},
    models::tests::{Pc, add, block_of, content, in_one_piece, in_pieces, others, put, volume},
};
use alloc::{collections::BTreeSet, vec};
use evolos_protocol::{BlockEvent, MAX_KEY_FILE};

const SHORT: &[u8; 11] = b"KEYS~1  KDB";
const FILE: &str = "/EVOLOS     /KEYS~1  KDB";
/// Clusters that `in_pieces` leaves free.
const OLD: [u32; 3] = [5, 6, 8];

fn old_keys() -> Vec<u8> {
    content(1300, 9)
}

/// As Windows writes the file.
fn with_keys(mut stick: Stick) -> Stick {
    let long = long_name_of_windows(KEY_FILE, SHORT);
    put(&mut stick, block_of(3), 32, &long);
    add(&mut stick, 3, 2, SHORT, 1300, &OLD);
    for (cluster, data) in OLD.iter().zip(old_keys().chunks(BLOCK)) {
        put(&mut stick, block_of(*cluster), 0, data);
    }
    stick
}

fn keys(stick: &Stick) -> Option<Vec<u8>> {
    let mut files = others(stick).into_iter();
    files
        .find(|file| file.name == FILE)
        .map(|file| file.content)
}

/// The files that are not from EvolOS.
fn private(stick: &Stick) -> Vec<Vec<u8>> {
    let files = others(stick).into_iter();
    let files = files.filter(|file| file.name != FILE);
    files.map(|file| file.content).collect()
}

fn replace(pc: &mut Pc, content: &[u8]) -> bool {
    pc.storage.models.replace_keys(content.into());
    pc.settle_keys()
}

#[test]
fn new_keys_replace_the_old_ones() {
    for free in [in_pieces, in_one_piece] {
        for bytes in [1, 512, 1300, 40_000, MAX_KEY_FILE] {
            let is_too_large = bytes > 60_000 && free(5);
            let new = content(bytes, 3);
            for before in [volume(free), with_keys(volume(|it| free(it) || it < 9))] {
                let kept = private(&before);
                let old = keys(&before);
                let mut pc = Pc::new(before);
                let room = pc.room() + old.as_ref().map_or(0, |_| 3 * 512);
                assert_eq!(replace(&mut pc, &new), !is_too_large);
                let expected = if is_too_large { old } else { Some(new.clone()) };
                assert_eq!(private(pc.stick()), kept);
                assert_eq!(keys(pc.stick()), expected);
                let used = expected.map_or(0, |keys| keys.len().div_ceil(BLOCK) * BLOCK);
                assert_eq!(pc.room(), room - used as u64);
                assert!(pc.storage.own.is_empty());
                assert!(replace(&mut pc, &old_keys()), "and once more");
                assert_eq!(keys(pc.stick()), Some(old_keys()));
            }
        }
    }
}

#[test]
fn an_empty_file_is_replaced_too() {
    let mut stick = with_keys(volume(|it| in_pieces(it) || it < 9));
    for cluster in OLD {
        crate::models::tests::link(&mut stick, cluster, 0);
    }
    put(&mut stick, block_of(3), 2 * 32 + 20, &[0; 12]);
    let mut pc = Pc::new(stick);
    assert!(replace(&mut pc, &old_keys()));
    assert_eq!(keys(pc.stick()), Some(old_keys()));
}

#[test]
fn a_power_cut_leaves_the_old_keys_or_the_new_ones() {
    let new = content(3000, 3);
    for before in [
        volume(in_pieces),
        with_keys(volume(|it| in_pieces(it) || it < 9)),
    ] {
        let (kept, old) = (private(&before), keys(&before));
        let life = |stick| {
            let mut pc = Pc::new(stick);
            replace(&mut pc, &new);
            pc.disks.0
        };
        let writes = life(before.clone()).writes;
        let mut seen = BTreeSet::new();
        for round in 0..2 * writes + 2 {
            let (cut, is_lossy) = (round / 2, round % 2 == 1);
            let mut stick = before.clone();
            stick.writes_left = Some(cut);
            let mut stick = life(stick);
            for again in [cut % 5, cut % 11, usize::MAX] {
                if is_lossy {
                    stick.restart(cut as u32);
                }
                stick.writes_left = Some(again);
                stick = Pc::new(stick).disks.0;
            }
            assert_eq!(private(&stick), kept, "after {cut}");
            let found = keys(&stick);
            assert!(found == old || found.as_ref() == Some(&new), "after {cut}");
            seen.insert(found == old);
            let mut pc = Pc::new(stick);
            assert!(pc.storage.own.is_empty(), "after {cut}");
            assert!(replace(&mut pc, &old_keys()), "after {cut}");
        }
        assert_eq!(seen.len(), 2);
    }
}

#[test]
fn a_disk_that_fails_keeps_its_keys() {
    let before = with_keys(volume(|it| in_pieces(it) || it < 9));
    let new = content(3000, 3);
    for fault in 0..200 {
        let mut pc = Pc::new(before.clone());
        pc.stick().writes_left = Some(fault);
        let is_copied = replace(&mut pc, &new);
        let left = pc.stick().writes_left.take();
        let mut pc = Pc::new(pc.disks.0);
        let expected = if is_copied { new.clone() } else { old_keys() };
        assert_eq!(keys(pc.stick()), Some(expected), "{fault}");
        assert!(pc.storage.own.is_empty());
        if left > Some(0) {
            assert!(is_copied);
            return;
        }
    }
    panic!("it never works");
}

#[test]
fn an_unusual_file_or_disk_is_never_changed() {
    let good = with_keys(volume(|it| in_pieces(it) || it < 9));
    let new = content(3000, 3);
    // A folder with this name, and a size that does not fit.
    for (block, place, byte) in [
        (block_of(3), 2 * 32 + 11, 0x10),
        (block_of(3), 2 * 32 + 29, 0x50),
        (crate::fat::tests::START, 16, 1),
    ] {
        let mut stick = good.clone();
        put(&mut stick, block, place, &[byte]);
        let entry = stick.blocks[&block_of(3)].clone();
        let mut pc = Pc::new(stick);
        assert!(!replace(&mut pc, &new), "{place}");
        assert_eq!(pc.stick().blocks[&block_of(3)], entry);
        assert!(pc.storage.own.is_empty());
    }
}

#[test]
fn keys_wait_for_a_model_and_every_wish_is_answered() {
    let mut pc = Pc::new(volume(in_one_piece));
    pc.begin_model("a", 3000);
    pc.storage.models.replace_keys(old_keys());
    pc.settle();
    assert_eq!(pc.storage.models.take_keys_answer(), None);
    pc.storage.library_connected();
    assert!(pc.settle_keys());
    assert_eq!(keys(pc.stick()), Some(old_keys()));

    pc.storage.models.replace_keys(vec![1]);
    pc.storage.disk(BlockEvent::Gone { disk: 1 });
    assert!(!pc.settle_keys());
    assert!(!replace(&mut pc, &[1]), "there is no disk");
}
