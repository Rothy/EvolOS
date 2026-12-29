use super::*;
use crate::{
    fat::tests::{Stick, long_name_of_windows},
    models::tests::{Pc, add, block_of, content, in_one_piece, in_pieces, others, put, volume},
};
use alloc::{collections::BTreeSet, vec};
use evolos_protocol::{BlockEvent, KeyFileEvent, KeyFileRequest, MAX_KEY_FILE, MAX_TEXT};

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
    pc.storage
        .models
        .replace_keys(Asker::Person, content.into());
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
    pc.storage.models.replace_keys(Asker::Person, old_keys());
    pc.settle();
    assert_eq!(pc.storage.models.take_keys_answers(), []);
    pc.storage.library_connected();
    assert!(pc.settle_keys());
    assert_eq!(keys(pc.stick()), Some(old_keys()));

    pc.storage.models.replace_keys(Asker::Person, vec![1]);
    pc.storage.disk(BlockEvent::Gone { disk: 1 });
    assert!(!pc.settle_keys());
    assert!(!replace(&mut pc, &[1]), "there is no disk");
}

/// The file as it was before the last change.
fn before_that(stick: &Stick) -> Option<Vec<u8>> {
    let mut files = others(stick).into_iter();
    let file = files.find(|file| file.name == OLD_FILE);
    file.map(|file| file.content)
}

const OLD_FILE: &str = "/EVOLOS     /KEYSOL~1KDB";

/// What the cell with the keys hears after a change of this file.
fn change(pc: &mut Pc, base: &[u8], content: &[u8]) -> Vec<KeyFileEvent> {
    pc.storage.take_key_events();
    ask(pc, base, content);
    pc.settle_wishes();
    pc.storage.work(&mut pc.disks, pc.time);
    pc.storage.take_key_events()
}

fn ask(pc: &mut Pc, base: &[u8], content: &[u8]) {
    let base = checksum(&[base]);
    let count = content.len().div_ceil(MAX_TEXT).max(1);
    for index in 0..count {
        let part = content.chunks(MAX_TEXT).nth(index).unwrap_or_default();
        pc.storage.key_request(KeyFileRequest::Save {
            base,
            data: part.into(),
            last: index + 1 == count,
        });
    }
}

fn is_saved(events: &[KeyFileEvent]) -> bool {
    let mut answers = events.iter().filter_map(|event| match event {
        KeyFileEvent::Saved(is_saved) => Some(*is_saved),
        _ => None,
    });
    let answer = answers.next().expect("there is no answer");
    assert_eq!(answers.next(), None);
    answer
}

fn told(events: &[KeyFileEvent]) -> Vec<u8> {
    let parts = events.iter().filter_map(|event| match event {
        KeyFileEvent::Content { data, .. } => Some(data.clone()),
        _ => None,
    });
    parts.flatten().collect()
}

/// Whether the files that are not about keys are the same.
fn is_kept(stick: &Stick, kept: &[Vec<u8>]) -> bool {
    let files = others(stick).into_iter();
    let files = files.filter(|file| file.name != FILE && file.name != OLD_FILE);
    let files: Vec<_> = files.map(|file| file.content).collect();
    files == kept
}

#[test]
fn a_changed_file_leaves_the_one_before() {
    for free in [in_pieces, in_one_piece] {
        let before = with_keys(volume(|it| free(it) || it < 9));
        let kept = private(&before);
        let mut pc = Pc::new(before);
        let mut old = old_keys();
        for bytes in [3000, 1, 5000, 512] {
            let new = content(bytes, bytes as u8);
            let events = change(&mut pc, &old, &new);
            assert!(is_saved(&events));
            assert_eq!(told(&events), new, "it is read again");
            assert_eq!(keys(pc.stick()), Some(new.clone()));
            assert_eq!(before_that(pc.stick()), Some(old));
            assert!(is_kept(pc.stick(), &kept));
            assert!(pc.storage.own.is_empty());
            old = new;
        }
    }
}

#[test]
fn the_first_file_needs_no_second_one() {
    let mut pc = Pc::new(volume(in_pieces));
    let new = content(3000, 3);
    assert!(is_saved(&change(&mut pc, &[], &new)));
    assert_eq!(keys(pc.stick()), Some(new));
    assert_eq!(before_that(pc.stick()), None);
}

#[test]
fn another_file_on_the_disk_is_not_lost() {
    let mut pc = Pc::new(with_keys(volume(|it| in_pieces(it) || it < 9)));
    for base in [&[][..], &content(1300, 8), &old_keys()[1..]] {
        let events = change(&mut pc, base, &content(3000, 3));
        assert!(!is_saved(&events));
        assert_eq!(told(&events), old_keys(), "the cell hears what is there");
        assert_eq!(keys(pc.stick()), Some(old_keys()));
        assert_eq!(before_that(pc.stick()), None);
    }
    let large = content(MAX_KEY_FILE + 1, 1);
    let events = change(&mut pc, &old_keys(), &large);
    assert!(events == [KeyFileEvent::Saved(false)]);
    assert!(change(&mut pc, &old_keys(), &[]) == [KeyFileEvent::Saved(false)]);
}

#[test]
fn a_full_disk_keeps_the_file() {
    let before = with_keys(volume(|it| in_pieces(it) || it < 9));
    let room = Pc::new(before.clone()).room() as usize;
    let most = room - old_keys().len().next_multiple_of(BLOCK);
    assert!(most < MAX_KEY_FILE);
    for (bytes, fits) in [(most, true), (most + 1, false), (room + 1, false)] {
        let mut pc = Pc::new(before.clone());
        let new = content(bytes, 3);
        assert_eq!(is_saved(&change(&mut pc, &old_keys(), &new)), fits);
        assert_eq!(keys(pc.stick()), Some(if fits { new } else { old_keys() }));
        assert!(pc.storage.own.is_empty());
    }
}

#[test]
fn a_power_cut_at_the_first_change_leaves_a_whole_file() {
    let before = with_keys(volume(|it| in_pieces(it) || it < 9));
    cut_the_power(before, old_keys(), None);
}

#[test]
fn a_power_cut_at_a_later_change_leaves_a_whole_file() {
    let first = content(900, 7);
    let mut pc = Pc::new(with_keys(volume(|it| in_pieces(it) || it < 9)));
    assert!(is_saved(&change(&mut pc, &old_keys(), &first)));
    cut_the_power(pc.disks.0, first, Some(old_keys()));
}

fn cut_the_power(mut before: Stick, old: Vec<u8>, backup: Option<Vec<u8>>) {
    let new = content(3000, 3);
    let life = |stick| {
        let mut pc = Pc::new(stick);
        change(&mut pc, &old, &new);
        pc.disks.0
    };
    before.writes = 0;
    let writes = life(before.clone()).writes;
    let mut seen = BTreeSet::new();
    for round in 0..2 * writes + 2 {
        let (cut, is_lossy) = (round / 2, round % 2 == 1);
        let mut stick = before.clone();
        stick.writes_left = Some(cut);
        let mut stick = life(stick);
        for again in [cut % 7, usize::MAX] {
            if is_lossy {
                stick.restart(cut as u32);
            }
            stick.writes_left = Some(again);
            stick = Pc::new(stick).disks.0;
        }
        let (now, then) = (keys(&stick), before_that(&stick));
        let is_new = now.as_ref() == Some(&new);
        assert!(is_new || now.as_ref() == Some(&old), "after {cut}");
        let is_first = then == backup;
        assert!(
            is_first && !is_new || then.as_ref() == Some(&old),
            "after {cut}"
        );
        assert!(is_kept(&stick, &kept()), "after {cut}");
        seen.insert((is_new, is_first));
        let mut pc = Pc::new(stick);
        assert!(pc.storage.own.is_empty(), "after {cut}");
        if cut % 4 == 0 {
            let now = now.unwrap();
            assert!(is_saved(&change(&mut pc, &now, &content(700, 1))));
        }
    }
    assert_eq!(seen.len(), 3);
}

/// What every disk here has besides the keys.
fn kept() -> Vec<Vec<u8>> {
    private(&with_keys(volume(|it| in_pieces(it) || it < 9)))
}

#[test]
fn a_disk_that_fails_keeps_the_file() {
    let before = with_keys(volume(|it| in_pieces(it) || it < 9));
    let new = content(3000, 3);
    for fault in 0..300 {
        let mut pc = Pc::new(before.clone());
        pc.stick().writes_left = Some(fault);
        let is_saved = is_saved(&change(&mut pc, &old_keys(), &new));
        let left = pc.stick().writes_left.take();
        let mut pc = Pc::new(pc.disks.0);
        let expected = if is_saved { new.clone() } else { old_keys() };
        assert_eq!(keys(pc.stick()), Some(expected), "{fault}");
        assert!(pc.storage.own.is_empty());
        if left > Some(0) {
            assert!(is_saved);
            return;
        }
    }
    panic!("it never works");
}

#[test]
fn a_person_and_the_keys_both_get_their_answer() {
    let mut pc = Pc::new(with_keys(volume(|it| in_pieces(it) || it < 9)));
    pc.storage.take_key_events();
    ask(&mut pc, &old_keys(), &content(3000, 3));
    let copied = content(900, 4);
    pc.storage
        .models
        .replace_keys(Asker::Person, copied.clone());
    assert!(pc.settle_keys());
    assert_eq!(keys(pc.stick()), Some(copied.clone()));
    let events = pc.storage.take_key_events();
    assert!(is_saved(&events), "the person was later");

    ask(&mut pc, &copied, &content(3000, 3));
    pc.storage.take_key_events();
    pc.storage.disk(BlockEvent::Gone { disk: 1 });
    pc.settle_wishes();
    pc.storage.work(&mut pc.disks, pc.time);
    let events = pc.storage.take_key_events();
    assert!(events == [KeyFileEvent::Saved(false)], "the keys stay open");
}
