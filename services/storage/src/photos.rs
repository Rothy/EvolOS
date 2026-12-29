//! Hands on the photos that a person put on the stick, one after the other.

use alloc::{
    collections::VecDeque,
    string::{String, ToString},
    vec::Vec,
};
use evolos_protocol::{
    BLOCK, MANY_BLOCKS, MAX_PHOTO_FILE, MAX_PHOTOS, MAX_TEXT, PHOTO_FOLDER, PhotosEvent,
    PhotosRequest,
};

use crate::{
    fat::{Chain, Disk, Entry, Shape},
    partitions::{Partition, starts},
};

/// More are not looked at. Some of them may be no photos.
const MOST: usize = MAX_PHOTOS * 2;
/// The letters of a name with its ending do not take more.
const LONGEST_HEAD: usize = 32;

/// A stick with photos, next to the disk that EvolOS runs from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub disk: u32,
    pub blocks: u64,
    pub start: u64,
}

#[derive(Default)]
pub struct Photos {
    other: Option<Place>,
    request: Option<PhotosRequest>,
    /// Those that were not asked for yet.
    rest: VecDeque<(String, Entry)>,
    open: Option<Open>,
    events: VecDeque<PhotosEvent>,
}

/// A photo on its way.
struct Open {
    name: String,
    shape: Shape,
    chain: Chain,
    /// The blocks of the cluster that comes next.
    blocks: core::ops::Range<u64>,
    /// Bytes that were not read yet.
    left: usize,
}

/// Where photos are on a disk.
pub fn find(disk: &mut impl Disk, partitions: &[Partition]) -> Option<u64> {
    starts(partitions).into_iter().find(|&start| {
        let shape = Shape::read(disk, start);
        let photos = shape.and_then(|shape| photos(disk, shape));
        photos.is_some_and(|photos| !photos.is_empty())
    })
}

fn photos(disk: &mut impl Disk, shape: Shape) -> Option<VecDeque<(String, Entry)>> {
    let files = shape.files(disk, &["EVOLOS", PHOTO_FOLDER], MOST)?;
    let photos = files.into_iter().filter(|(name, _)| is_photo(name));
    Some(photos.collect())
}

impl Photos {
    /// The stick that came last counts, if EvolOS runs from a disk inside the PC.
    /// Nobody can put photos there with another PC.
    pub fn other(&self, is_inside: bool) -> Option<Place> {
        self.other.filter(|_| is_inside)
    }

    pub fn found(&mut self, place: Place, is_inside: bool) {
        self.other = Some(place);
        self.changed(is_inside);
    }

    pub fn remove(&mut self, disk: u32, is_inside: bool) {
        if self.other.take_if(|other| other.disk == disk).is_some() {
            self.changed(is_inside);
        }
    }

    /// What was read so far says nothing about the other disk.
    fn changed(&mut self, is_inside: bool) {
        if is_inside {
            self.no_stick();
        }
    }

    pub fn request(&mut self, request: PhotosRequest) {
        self.events.clear();
        self.open = None;
        self.request = Some(request);
    }

    /// Whether there is something to read now.
    pub fn is_due(&self) -> bool {
        self.request.is_some() || self.open.is_some() && self.events.is_empty()
    }

    pub fn next_event(&mut self) -> Option<PhotosEvent> {
        self.events.pop_front()
    }

    pub fn no_stick(&mut self) {
        self.rest.clear();
        if self.request.take().is_some() || self.open.take().is_some() {
            self.events.clear();
            self.events.push_back(PhotosEvent::NoStick);
        }
    }

    /// Reads a little, so that other work never waits long.
    pub fn work(&mut self, mut disk: impl Disk, start: u64) {
        if !self.is_due() {
            return;
        }
        if let Some(request) = self.request.take() {
            if self.begin(&mut disk, start, request).is_none() {
                self.rest.clear();
                self.events.push_back(PhotosEvent::NoStick);
            }
        } else if let Some(mut open) = self.open.take() {
            match open.read(&mut disk) {
                Some(data) => {
                    let name = &open.name;
                    let mut parts = data.chunks(MAX_TEXT - LONGEST_HEAD).peekable();
                    while let Some(part) = parts.next() {
                        self.events.push_back(PhotosEvent::Part {
                            name: name.clone(),
                            data: part.into(),
                            last: open.left == 0 && parts.peek().is_none(),
                        });
                    }
                    self.open = Some(open).filter(|open| open.left > 0);
                }
                None => self
                    .events
                    .push_back(PhotosEvent::Skipped { name: open.name }),
            }
        }
    }

    /// `None` if the stick does not answer.
    fn begin(&mut self, disk: &mut impl Disk, start: u64, request: PhotosRequest) -> Option<()> {
        let shape = Shape::read(disk, start)?;
        if request == PhotosRequest::First {
            self.rest = photos(disk, shape)?;
        }
        let Some((name, entry)) = self.rest.pop_front() else {
            self.events.push_back(PhotosEvent::End);
            return Some(());
        };
        let left = entry.bytes as usize;
        if left == 0 || left > MAX_PHOTO_FILE {
            self.events.push_back(PhotosEvent::Skipped { name });
            return Some(());
        }
        self.open = Some(Open {
            name,
            shape,
            chain: Chain::new(shape, entry.cluster),
            blocks: 0..0,
            left,
        });
        Some(())
    }
}

impl Open {
    fn read(&mut self, disk: &mut impl Disk) -> Option<Vec<u8>> {
        if self.blocks.is_empty() {
            let first = self.chain.next(disk)??;
            self.blocks = first..first + self.shape.blocks_per_cluster;
        }
        let most = self.left.div_ceil(BLOCK).min(MANY_BLOCKS);
        let count = most.min((self.blocks.end - self.blocks.start) as usize);
        let mut data = disk.read_many(self.blocks.start, count)?;
        self.blocks.start += count as u64;
        data.truncate(self.left);
        self.left -= data.len();
        Some(data)
    }
}

/// Windows shortens the ending "jpeg" to "JPE".
fn is_photo(name: &str) -> bool {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending.to_string());
    ending.is_some_and(|ending| ending == "JPG" || ending == "JPE")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fat::tests::{START, Stick, add_folder, stick},
        models::tests::{in_pieces, volume},
        other_keys::tests::Pc,
    };
    use alloc::vec;
    use evolos_protocol::BlockEvent;

    const PLACES: [u32; 3] = [30_000, 31_000, 32_000];
    const SIZES: [usize; 3] = [200_000, 1, 1024];

    fn with_photos() -> Stick {
        let mut stick = stick(1);
        let files = [
            (b"A       JPG", PLACES[0], SIZES[0]),
            (b"NOTES   TXT", 33_000, 10),
            (b"B~1     JPE", PLACES[1], SIZES[1]),
            (b"BIG     JPG", 34_000, MAX_PHOTO_FILE + 1),
            (b"C       JPG", PLACES[2], SIZES[2]),
        ];
        add_folder(&mut stick, b"PHOTOS     ", 29_000, &files);
        for (index, cluster) in PLACES.into_iter().enumerate() {
            let first = crate::fat::tests::block_of(cluster);
            for block in 0..SIZES[index].div_ceil(BLOCK) as u64 {
                let content = vec![index as u8 + block as u8; BLOCK];
                stick.blocks.insert(first + block, content);
            }
        }
        stick
    }

    /// The answer to one request.
    fn ask(
        photos: &mut Photos,
        stick: &mut Stick,
        request: PhotosRequest,
    ) -> (Vec<u8>, PhotosEvent) {
        photos.request(request);
        let mut all = Vec::new();
        for _ in 0..1000 {
            photos.work(&mut *stick, START);
            while let Some(event) = photos.next_event() {
                assert!(event != PhotosEvent::End || all.is_empty());
                match event {
                    PhotosEvent::Part { ref data, last, .. } => {
                        assert!(!data.is_empty() && data.len() < MAX_TEXT);
                        all.extend_from_slice(data);
                        if last {
                            assert!(!photos.is_due() && photos.next_event().is_none());
                            return (all, event);
                        }
                    }
                    _ => return (all, event),
                }
            }
        }
        panic!("it never ends");
    }

    #[test]
    fn photos_come_one_after_the_other() {
        let mut stick = with_photos();
        let mut photos = Photos::default();
        for _ in 0..2 {
            let mut request = PhotosRequest::First;
            for (index, name) in ["A.JPG", "B~1.JPE", "BIG.JPG", "C.JPG"]
                .into_iter()
                .enumerate()
            {
                let (data, end) = ask(&mut photos, &mut stick, request);
                request = PhotosRequest::Next;
                if index == 2 {
                    assert_eq!(end, PhotosEvent::Skipped { name: name.into() });
                    continue;
                }
                let index = index.min(2);
                assert!(matches!(end, PhotosEvent::Part { name: it, .. } if it == name));
                let index = if name == "C.JPG" { 2 } else { index };
                assert_eq!(data.len(), SIZES[index]);
                let right =
                    |(place, byte): (usize, &u8)| *byte == index as u8 + (place / BLOCK) as u8;
                assert!(data.iter().enumerate().all(right));
            }
            assert_eq!(
                ask(&mut photos, &mut stick, request),
                (vec![], PhotosEvent::End)
            );
        }
    }

    /// What the first request brings, and whether it could be read.
    fn first(pc: &mut Pc) -> PhotosEvent {
        pc.storage.photos_request(PhotosRequest::First);
        pc.heard();
        pc.storage.next_photos_event().expect("no answer")
    }

    fn is_photo_a(event: &PhotosEvent) -> bool {
        matches!(event, PhotosEvent::Part { name, .. } if name == "A.JPG")
    }

    #[test]
    fn an_installed_evolos_takes_the_photos_of_a_stick() {
        let mut pc = Pc::new(volume(in_pieces));
        pc.heard();
        assert_eq!(first(&mut pc), PhotosEvent::End, "none are on the disk");
        let mut outside = with_photos();
        outside
            .blocks
            .insert(0, volume(in_pieces).blocks[&0].clone());
        pc.plug(2, outside);
        pc.heard();
        assert!(is_photo_a(&first(&mut pc)));
        assert_eq!(pc.disks[&2].writes, 0);

        // It is pulled out in the middle.
        pc.storage.disk(BlockEvent::Gone { disk: 2 });
        assert_eq!(pc.storage.next_photos_event(), Some(PhotosEvent::NoStick));
        pc.storage.photos_request(PhotosRequest::Next);
        pc.heard();
        assert_eq!(pc.storage.next_photos_event(), Some(PhotosEvent::End));
        assert_eq!(first(&mut pc), PhotosEvent::End);
    }

    #[test]
    fn who_starts_from_a_stick_uses_the_photos_there() {
        let mut photos = Photos::default();
        let place = Place {
            disk: 2,
            blocks: 100,
            start: START,
        };
        photos.found(place, false);
        assert_eq!(photos.other(false), None);
        assert_eq!(photos.other(true), Some(place));
        photos.remove(3, true);
        assert_eq!(photos.other(true), Some(place));
        photos.remove(2, true);
        assert_eq!(photos.other(true), None);
    }

    #[test]
    fn there_may_be_no_folder_and_no_stick() {
        let mut photos = Photos::default();
        let end = ask(&mut photos, &mut stick(1), PhotosRequest::First);
        assert_eq!(end.1, PhotosEvent::End);
        let mut broken = with_photos();
        broken.fails_after = Some(4);
        let end = ask(&mut photos, &mut broken, PhotosRequest::First);
        assert_eq!(end.1, PhotosEvent::NoStick);
        photos.no_stick();
        assert_eq!(photos.next_event(), None);
        photos.request(PhotosRequest::First);
        photos.no_stick();
        assert_eq!(photos.next_event(), Some(PhotosEvent::NoStick));
    }

    #[test]
    fn a_photo_that_cannot_be_read_is_left_out() {
        let mut stick = with_photos();
        let mut photos = Photos::default();
        photos.request(PhotosRequest::First);
        photos.work(&mut stick, START);
        photos.work(&mut stick, START);
        while photos.next_event().is_some() {}
        stick.fails_after = Some(0);
        photos.work(&mut stick, START);
        let skipped = PhotosEvent::Skipped {
            name: "A.JPG".into(),
        };
        assert_eq!(photos.next_event(), Some(skipped));
        stick.fails_after = None;
        let next = ask(&mut photos, &mut stick, PhotosRequest::Next);
        assert_eq!(next.0.len(), SIZES[1]);
    }
}
