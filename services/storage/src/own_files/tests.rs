use super::*;
use crate::{
    fat::{
        WAS_REMOVED,
        tests::{START, Stick, long_name_of_windows, stick},
    },
    models::tests::BLOCKS,
};
use alloc::{collections::BTreeMap, vec};

const DISK: u32 = 4;
const TIME: Duration = Duration::from_secs(1);

type All = BTreeMap<u32, Stick>;

fn content(bytes: usize) -> Vec<u8> {
    (0..bytes).map(|place| (place / 7 % 251) as u8).collect()
}

/// Several parts, as Windows writes a name with more than 13 letters.
fn long_names(name: &str, short: &[u8; 11]) -> Vec<[u8; 32]> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let count = units.len().div_ceil(13);
    let parts = units.chunks(13).enumerate().map(|(index, part)| {
        let part = String::from_utf16(part).unwrap();
        let mut entry = long_name_of_windows(&part, short);
        let is_last = index + 1 == count;
        entry[0] = (index as u8 + 1) | if is_last { 0x40 } else { 0 };
        entry
    });
    let mut parts: Vec<_> = parts.collect();
    parts.reverse();
    parts
}

fn entry(short: &[u8; 11], attributes: u8, cluster: u32, bytes: usize) -> [u8; 32] {
    let mut entry = [0; 32];
    entry[..11].copy_from_slice(short);
    entry[11] = attributes;
    entry[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
    entry[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
    entry[28..].copy_from_slice(&(bytes as u32).to_le_bytes());
    entry
}

/// With a top folder that has music in it and in the folder "Sommer & Meer".
fn with_music() -> Stick {
    let mut stick = stick(1);
    let mut inner = vec![
        entry(b".          ", 0x10, 200, 0),
        entry(b"..         ", 0x10, 0, 0),
    ];
    inner.extend(long_names("Über den Wolken, live.mp3", b"BERDEN~1MP3"));
    inner.push(entry(b"BERDEN~1MP3", 0x20, 100, 9000));
    inner.push(entry(b"HIDDEN  MP3", 0x22, 300, 9000));
    inner.push(entry(b"\xE5LD     MP3", 0x20, 300, 9000));
    // Belongs to a file that another system removed.
    inner.extend(long_names("wrong name.mp3", b"WRONGN~1MP3"));
    let mut small = entry(b"SONG    WAV", 0x20, 400, 1);
    small[12] = 0x18;
    inner.push(small);
    inner.push(entry(b"NOTES   TXT", 0x20, 300, 9000));
    inner.push(entry(b"EMPTY   MP3", 0x20, 0, 0));
    inner.push(entry(b".._     MP3", 0x20, 300, 9000));
    stick.add_folder_at(200, &inner);

    let mut top = vec![entry(b"EVOLOS     ", 0x10, 3, 0)];
    top.extend(long_names("Sommer & Meer", b"SOMMER~1   "));
    top.push(entry(b"SOMMER~1   ", 0x10, 200, 0));
    top.push(entry(b"FIRST   MP3", 0x20, 300, 5));
    stick.add_folder_at(2, &top);
    let song = content(9000);
    stick.add_content(&[100, 101, 102, 500, 501, 7000, 7001, 7002, 7003], &song);
    stick.add_content(&[300], b"First");
    stick
}

fn plugged(stick: Stick) -> (OwnFiles, All) {
    let mut files = OwnFiles::default();
    files.found(DISK, BLOCKS, &mut stick.clone(), vec![START]);
    files.user_connected();
    (files, All::from([(DISK, stick)]))
}

fn find(files: &mut OwnFiles, disks: &mut All) -> (Vec<OwnFile>, bool) {
    files.request(OwnFilesRequest::Find(vec!["mp3".into(), "wav".into()]));
    searched(files, disks)
}

fn searched(files: &mut OwnFiles, disks: &mut All) -> (Vec<OwnFile>, bool) {
    let mut found = Vec::new();
    let mut now = Duration::ZERO;
    for _ in 0..10_000 {
        while let Some(event) = files.next_event() {
            match event {
                OwnFilesEvent::Begin => found.clear(),
                OwnFilesEvent::File(file) => found.push(file),
                OwnFilesEvent::End { is_all } => {
                    assert_eq!(files.due(), None);
                    return (found, is_all);
                }
            }
        }
        now += TIME;
        files.search(disks, now);
    }
    panic!("it never ends");
}

fn names(files: &[OwnFile]) -> Vec<String> {
    let name = |file: &OwnFile| format!("{}|{}", file.folder, file.name);
    let mut names: Vec<_> = files.iter().map(name).collect();
    names.sort();
    names
}

/// Reads as the player does.
fn read(files: &mut OwnFiles, disks: &mut All, file: u32, mut at: u64) -> Option<Vec<u8>> {
    let mut all = Vec::new();
    let mut now = Duration::ZERO;
    loop {
        files.player_request(OpenFileRequest::Read { file, at });
        let mut answers = (0..100).filter_map(|_| {
            now += TIME;
            files.read(disks, now);
            files.next_answer()
        });
        match answers.next().expect("there is always an answer") {
            Answer::Part {
                file: number,
                at: place,
                data,
            } => {
                assert_eq!((number, place), (file, at));
                at += data.len() as u64;
                all.extend(&data);
                // Only the last block is not whole.
                if data.is_empty() || !at.is_multiple_of(BLOCK as u64) {
                    return Some(all);
                }
            }
            Answer::Event(OpenFileEvent::Failed { file: number }) => {
                assert_eq!(number, file);
                return None;
            }
            other => panic!("{other:?}"),
        }
    }
}

fn open(files: &mut OwnFiles, file: &OwnFile) {
    files.request(OwnFilesRequest::Open(file.number));
    assert_eq!(
        files.next_answer(),
        Some(Answer::Event(OpenFileEvent::Opened {
            file: file.number,
            ending: file.name.rsplit_once('.').unwrap().1.to_lowercase(),
            bytes: file.bytes,
        }))
    );
}

#[test]
fn music_is_found_with_the_name_that_a_person_gave() {
    let (mut files, mut disks) = plugged(with_music());
    let (found, is_all) = find(&mut files, &mut disks);
    assert!(is_all);
    let expected = [
        "Sommer & Meer|song.wav",
        "Sommer & Meer|Über den Wolken, live.mp3",
        "|FIRST.MP3",
    ];
    assert_eq!(names(&found), expected);
    assert_eq!(disks[&DISK].writes, 0);
}

#[test]
fn a_file_in_pieces_is_read_from_any_place() {
    let (mut files, mut disks) = plugged(with_music());
    let (found, _) = find(&mut files, &mut disks);
    let song = found.iter().find(|file| file.bytes == 9000).unwrap();
    open(&mut files, song);
    let expected = content(9000);
    for at in [0, 8704, 512, 5120, 0] {
        let data = read(&mut files, &mut disks, song.number, at as u64);
        assert_eq!(data.as_deref(), Some(&expected[at..]), "{at}");
    }
    // Neither another file nor a place inside a block is an answer.
    for (file, at) in [(song.number + 1, 0), (song.number, 100)] {
        files.player_request(OpenFileRequest::Read { file, at });
        files.read(&mut disks, Duration::MAX);
        assert_eq!(files.next_answer(), None);
    }
}

#[test]
fn only_an_open_file_can_be_read() {
    let (mut files, mut disks) = plugged(with_music());
    let (found, _) = find(&mut files, &mut disks);
    let request = OpenFileRequest::Read {
        file: found[0].number,
        at: 0,
    };
    files.player_request(request);
    files.read(&mut disks, TIME);
    assert_eq!(files.next_answer(), None);

    open(&mut files, &found[0]);
    files.request(OwnFilesRequest::Close);
    let closed = Some(Answer::Event(OpenFileEvent::Closed));
    assert_eq!(files.next_answer(), closed);
    files.player_request(request);
    files.read(&mut disks, TIME);
    assert_eq!(files.next_answer(), None);

    files.request(OwnFilesRequest::Open(99));
    let failed = OpenFileEvent::Failed { file: 99 };
    assert_eq!(files.next_answer(), Some(Answer::Event(failed)));
}

#[test]
fn a_stick_that_is_pulled_out_ends_its_file_and_its_list() {
    let (mut files, mut disks) = plugged(with_music());
    let (found, _) = find(&mut files, &mut disks);
    open(&mut files, &found[0]);
    files.remove(DISK + 1);
    assert_eq!((files.next_answer(), files.next_event()), (None, None));
    files.remove(DISK);
    let file = found[0].number;
    let failed = Answer::Event(OpenFileEvent::Failed { file });
    assert_eq!(files.next_answer(), Some(failed));
    assert_eq!(searched(&mut files, &mut disks), (vec![], true));

    // The same stick again has new numbers, so an old one never means another file.
    let mut stick = with_music();
    files.found(DISK + 2, BLOCKS, &mut stick, vec![0, START]);
    disks.insert(DISK + 2, stick);
    let (again, _) = searched(&mut files, &mut disks);
    assert_eq!(names(&again), names(&found));
    let old = found.iter().map(|file| file.number).max();
    assert!(again.iter().all(|file| Some(file.number) > old));
}

#[test]
fn a_disk_that_fails_for_a_moment_is_asked_again() {
    let (mut files, mut disks) = plugged(with_music());
    files.request(OwnFilesRequest::Find(vec!["mp3".into()]));
    disks.get_mut(&DISK).unwrap().fails_after = Some(3);
    let mut now = Duration::ZERO;
    for _ in 0..8 {
        files.search(&mut disks, now);
        now += Duration::from_millis(100);
    }
    disks.get_mut(&DISK).unwrap().fails_after = None;
    let (found, is_all) = searched(&mut files, &mut disks);
    assert_eq!((found.len(), is_all), (2, true));

    open(&mut files, &found[0]);
    let file = found[0].number;
    files.player_request(OpenFileRequest::Read { file, at: 0 });
    let mut fail = |files: &mut OwnFiles, times: u32| {
        for _ in 0..times {
            now += TIME;
            disks.get_mut(&DISK).unwrap().fails_after = Some(0);
            files.read(&mut disks, now);
            files.search(&mut disks, now);
        }
    };
    fail(&mut files, 4);
    assert_eq!(files.next_answer(), None);
    fail(&mut files, 1);
    let failed = Answer::Event(OpenFileEvent::Failed { file });
    assert_eq!(files.next_answer(), Some(failed));

    files.request(OwnFilesRequest::Find(vec!["mp3".into()]));
    assert_eq!(files.next_event(), Some(OwnFilesEvent::Begin));
    fail(&mut files, 7);
    let end = OwnFilesEvent::End { is_all: false };
    assert_eq!(files.next_event(), Some(end));
}

#[test]
fn folders_and_files_that_lead_in_a_circle_end() {
    let mut stick = with_music();
    // A folder that holds itself, and a file whose clusters never end.
    stick.add_folder_at(200, &[entry(b"AGAIN      ", 0x10, 200, 0)]);
    stick.link(300, 300);
    let (mut files, mut disks) = plugged(stick);
    let (found, is_all) = find(&mut files, &mut disks);
    assert_eq!((found.len(), is_all), (1, false));
    open(&mut files, &found[0]);
    let data = read(&mut files, &mut disks, found[0].number, 0);
    assert_eq!(data.unwrap(), b"First");

    // The table ends before the file does, or leads out of the volume.
    for next in [u32::MAX, 0x0FFF_0000, 0, 1] {
        let mut stick = with_music();
        stick.link(101, next);
        let (mut files, mut disks) = plugged(stick);
        let (found, _) = find(&mut files, &mut disks);
        let song = found.iter().find(|file| file.bytes == 9000).unwrap();
        open(&mut files, song);
        assert_eq!(read(&mut files, &mut disks, song.number, 0), None);
    }
}

/// A volume with exFAT and clusters of 1 KB, as the specification describes it.
/// Its top folder begins in cluster 5.
fn ex_fat() -> Stick {
    let mut stick = Stick::default();
    let mut head = vec![0; BLOCK];
    head[3..11].copy_from_slice(b"EXFAT   ");
    for (place, value) in [(80, 24_u32), (84, 100), (88, 200), (92, 12_000), (96, 5)] {
        head[place..place + 4].copy_from_slice(&value.to_le_bytes());
    }
    (head[108], head[109], head[110]) = (9, 1, 1);
    head[510..].copy_from_slice(&[0x55, 0xAA]);
    stick.blocks.insert(START, head);
    let long = "A long name with more than fifteen letters.mp3";
    let song = content(5000);
    let mut top = vec![[0x81; 32], [0x83; 32]];
    top.extend(ex_entries("Musik", 0x10, 20, 1024, true));
    top.extend(ex_entries("Hidden.mp3", 0x22, 30, 100, true));
    top.extend(ex_entries(long, 0x20, 40, 5000, false));
    let mut removed = ex_entries("Old.mp3", 0x20, 30, 100, true);
    removed.iter_mut().for_each(|entry| entry[0] &= 0x7F);
    top.extend(removed);
    ex_put(&mut stick, &[5, 9], top.as_flattened());
    let inner = ex_entries("Lied.WAV", 0x20, 60, 5000, true);
    ex_put(&mut stick, &[20], inner.as_flattened());
    ex_put(&mut stick, &[40, 41, 90, 91, 80], &song);
    for (index, part) in song.chunks(1024).enumerate() {
        ex_put(&mut stick, &[60 + index as u32], part);
        ex_link(&mut stick, 60 + index as u32, 0);
    }
    stick
}

fn ex_link(stick: &mut Stick, cluster: u32, next: u32) {
    let place = cluster as usize * 4;
    let block = START + 24 + (place / BLOCK) as u64;
    stick.put(block, place % BLOCK, &next.to_le_bytes());
}

fn ex_put(stick: &mut Stick, clusters: &[u32], data: &[u8]) {
    for (index, cluster) in clusters.iter().enumerate() {
        let next = clusters.get(index + 1).copied().unwrap_or(u32::MAX);
        ex_link(stick, *cluster, next);
        let part = data.chunks(1024).nth(index).unwrap_or_default();
        for (index, part) in part.chunks(BLOCK).enumerate() {
            let block = START + 200 + u64::from(cluster - 2) * 2 + index as u64;
            stick.put(block, 0, part);
        }
    }
}

fn ex_entries(name: &str, kind: u8, first: u32, bytes: u64, in_row: bool) -> Vec<[u8; 32]> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut file = [0; 32];
    file[0] = 0x85;
    file[1] = 1 + units.len().div_ceil(15) as u8;
    file[4] = kind;
    let mut place = [0; 32];
    place[0] = 0xC0;
    place[1] = if in_row { 3 } else { 1 };
    place[3] = units.len() as u8;
    place[8..16].copy_from_slice(&bytes.to_le_bytes());
    place[20..24].copy_from_slice(&first.to_le_bytes());
    place[24..].copy_from_slice(&bytes.to_le_bytes());
    let names = units.chunks(15).map(|part| {
        let mut entry = [0; 32];
        entry[0] = 0xC1;
        for (place, unit) in entry[2..].as_chunks_mut::<2>().0.iter_mut().zip(part) {
            *place = unit.to_le_bytes();
        }
        entry
    });
    [file, place].into_iter().chain(names).collect()
}

#[test]
fn a_large_stick_with_ex_fat_works_as_well() {
    let (mut files, mut disks) = plugged(ex_fat());
    let (found, is_all) = find(&mut files, &mut disks);
    assert!(is_all);
    let expected = [
        "Musik|Lied.WAV",
        "|A long name with more than fifteen letters.mp3",
    ];
    assert_eq!(names(&found), expected);
    let song = content(5000);
    for file in &found {
        open(&mut files, file);
        for at in [0, 4608, 2048, 1536] {
            let data = read(&mut files, &mut disks, file.number, at as u64);
            assert_eq!(data.as_deref(), Some(&song[at..]), "{} {at}", file.name);
        }
    }
}

#[test]
fn an_ex_fat_volume_that_makes_no_sense_is_left_alone() {
    for (place, value) in [
        (510, 0),
        (108, 8),
        (108, 13),
        (109, 30),
        (110, 0),
        (84, 1),
        (106, 1),
    ] {
        let mut stick = ex_fat();
        stick.put(START, place, &[value]);
        assert!(Volume::read(&mut stick, START).is_none(), "{place} {value}");
    }
    assert!(Volume::read(&mut ex_fat(), START).is_some());
    // Files that end outside of it.
    let mut stick = ex_fat();
    let far = ex_entries("Far.mp3", 0x20, 11_990, 1 << 20, true);
    ex_put(&mut stick, &[5], far.as_flattened());
    let (mut files, mut disks) = plugged(stick);
    let (found, _) = find(&mut files, &mut disks);
    open(&mut files, &found[0]);
    assert_eq!(read(&mut files, &mut disks, found[0].number, 0), None);
}

#[test]
fn a_damaged_long_name_gives_way_to_the_short_one() {
    let names_with = |change: fn(&mut Vec<[u8; 32]>)| {
        let mut entries = long_names("Mein liebstes Lied.mp3", b"MEINLI~1MP3");
        entries.push(entry(b"MEINLI~1MP3", 0x20, 300, 5));
        change(&mut entries);
        let mut stick = with_music();
        stick.add_folder_at(200, &entries);
        let (mut files, mut disks) = plugged(stick);
        names(&find(&mut files, &mut disks).0)[0].clone()
    };
    let whole = "Sommer & Meer|Mein liebstes Lied.mp3";
    let short = "Sommer & Meer|MEINLI~1.MP3";
    assert_eq!(names_with(|_| {}), whole);
    assert_eq!(names_with(|entries| entries.swap(0, 1)), short);
    assert_eq!(names_with(|entries| entries[1][13] ^= 1), short);
    assert_eq!(names_with(|entries| entries[0][0] = 0x7F), short);
    assert_eq!(names_with(|entries| _ = entries.remove(1)), short);
    assert_eq!(names_with(|entries| entries[1][0] = WAS_REMOVED), short);
}

#[test]
fn long_texts_keep_both_ends() {
    let name = format!("{}.mp3", "é".repeat(300));
    let cut = shortened(&name, 120);
    assert_eq!(cut.chars().count(), 120);
    assert!(cut.starts_with('é') && cut.ends_with("é.mp3"));
    assert_eq!(shortened("a\n\u{0}b", 120), "ab");
}
