//! Writes the report about the hardware into its file.

use evolos_protocol::BLOCK;
use evolos_saved::{FOLDER, REPORT, REPORT_BYTES, REPORT_HEADER, fill_report};

use crate::fat::{Disk, find};

/// Writes only blocks that differ, which is gentle to the stick, and returns
/// how many. The first one is the last, because until then it says that the
/// report is not finished. The error continues the sentence "the hardware report ...".
pub fn save(disk: &mut impl Disk, start: u64, text: &str) -> Result<usize, &'static str> {
    let data = fill_report(text).filter(|data| data.starts_with(REPORT_HEADER.as_bytes()));
    let data = data.ok_or("is broken")?;
    let place = find(disk, start, &["EVOLOS", FOLDER], REPORT)
        .filter(|place| place.bytes as usize == REPORT_BYTES)
        .ok_or("has no file")?;
    let first = place.block(0).and_then(|block| disk.read(block));
    if !first.is_some_and(|data| data.starts_with(REPORT_HEADER.as_bytes())) {
        return Err("has a file of somebody else");
    }
    write(disk, &data, |index| place.block(index)).ok_or("cannot be written")
}

fn write(disk: &mut impl Disk, data: &[u8], place: impl Fn(usize) -> Option<u64>) -> Option<usize> {
    let mut written = 0;
    for (index, new) in data.chunks(BLOCK).enumerate().rev() {
        let block = place(index)?;
        if disk.read(block)? != new {
            if index == 0 && written > 0 {
                disk.flush()?;
            }
            disk.write(block, new)?;
            written += 1;
        }
    }
    if written > 0 {
        disk.flush()?;
        for (index, new) in data.chunks(BLOCK).enumerate() {
            if disk.read(place(index)?)? != new {
                return None;
            }
        }
    }
    Some(written)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fat::tests::{START, Stick, block_of, stick};
    use alloc::{format, vec, vec::Vec};
    use evolos_saved::unfinished_report;

    const CLUSTER: u32 = 200;
    const NAME: &[u8; 11] = b"HARDWARETXT";

    pub fn add_file(stick: &mut Stick) {
        stick.add_file(NAME, CLUSTER, &fill_report(REPORT_HEADER).unwrap());
    }

    pub fn content(stick: &Stick) -> Vec<u8> {
        let first = block_of(CLUSTER);
        let blocks = first..first + (REPORT_BYTES / BLOCK) as u64;
        blocks
            .flat_map(|block| stick.blocks[&block].clone())
            .collect()
    }

    #[test]
    fn only_what_is_new_is_written() {
        let mut stick = stick(3000);
        add_file(&mut stick);
        let long = format!("{REPORT_HEADER}{}", "device\n".repeat(200));
        assert_eq!(save(&mut stick, START, &long), Ok(3));
        assert_eq!(save(&mut stick, START, &long), Ok(0));
        assert_eq!((stick.writes, stick.flushes), (3, 2));
        assert_eq!(content(&stick), fill_report(&long).unwrap());
        let short = format!("{REPORT_HEADER}one\n");
        assert_eq!(save(&mut stick, START, &short), Ok(3));
        assert_eq!(content(&stick), fill_report(&short).unwrap());
    }

    #[test]
    fn a_power_cut_leaves_the_notice() {
        let mut stick = stick(3000);
        let unfinished = fill_report(&unfinished_report("Model: x\n")).unwrap();
        stick.add_file(NAME, CLUSTER, &unfinished);
        let report = format!("{REPORT_HEADER}{}", "device\n".repeat(200));
        for writes in 0..3 {
            let mut cut = stick.clone();
            cut.writes_left = Some(writes);
            assert!(save(&mut cut, START, &report).is_err());
            assert_eq!(content(&cut)[..BLOCK], unfinished[..BLOCK]);
            cut.writes_left = None;
            assert_eq!(save(&mut cut, START, &report), Ok(3 - writes));
        }
    }

    #[test]
    fn other_files_stay_as_they_are() {
        let report = format!("{REPORT_HEADER}new\n");
        let mut without = stick(3000);
        let mut foreign = stick(3000);
        foreign.add_file(NAME, CLUSTER, &vec![b'x'; REPORT_BYTES]);
        let mut short = stick(3000);
        short.add_file(NAME, CLUSTER, REPORT_HEADER.as_bytes());
        for stick in [
            &mut without,
            &mut foreign,
            &mut short,
            &mut Stick::default(),
        ] {
            assert!(save(stick, START, &report).is_err());
            assert_eq!(stick.writes, 0);
        }
        let mut good = stick(3000);
        add_file(&mut good);
        assert!(save(&mut good, START, "something else").is_err());
        let endless = REPORT_HEADER.repeat(REPORT_BYTES);
        assert!(save(&mut good, START, &endless).is_err());
        assert_eq!(good.writes, 0);
        good.writes_left = Some(0);
        assert!(save(&mut good, START, &report).is_err());
    }
}
