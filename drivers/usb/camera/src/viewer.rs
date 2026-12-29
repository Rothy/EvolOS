//! The way of the pictures through memory that two cells share: from the driver
//! of the controller to this one, and on to the program that shows them.

use alloc::vec::Vec;
use core::{ops::Range, time::Duration};
use evolos_cell::{
    Handle, Registers,
    api::{Error, Rights},
};
use evolos_protocol::{
    CameraEvent, CameraRequest, Link, MAX_PICTURE, ROUND, STREAM_MEMORY, STREAM_PARTS, packets,
};

use crate::{
    camera::{Bus, Camera},
    picture::Picture,
};

/// Copies whole words, because both sides see this memory.
fn read(memory: &Registers, place: Range<usize>, target: &mut Vec<u8>) {
    target.clear();
    let words = place.clone().step_by(8);
    target.extend(words.flat_map(|offset| memory.read::<u64>(offset).to_le_bytes()));
    target.truncate(place.len());
}

fn write(memory: &Registers, bytes: &[u8]) {
    for (index, word) in bytes.chunks(8).enumerate() {
        let mut all = [0; 8];
        all[..word.len()].copy_from_slice(word);
        memory.write(index * 8, u64::from_le_bytes(all));
    }
}

/// Where the driver of the controller puts the packets of a stream.
pub struct Stream {
    memory: Registers<'static>,
    packet: Vec<u8>,
}

impl Stream {
    pub fn new(memory: &Handle) -> Stream {
        let memory = Registers::map_to_read(memory).expect("room for the stream");
        assert_eq!(memory.bytes(), STREAM_MEMORY);
        Stream {
            memory,
            packet: Vec::new(),
        }
    }

    /// Goes through the packets of one part, `None` for one that got lost.
    pub fn read(&mut self, part: u8, lengths: &[u16], mut each: impl FnMut(Option<&[u8]>)) {
        let start = usize::from(part) * (STREAM_MEMORY / STREAM_PARTS);
        for place in packets(lengths) {
            let place = place.filter(|it| start + it.end <= STREAM_MEMORY);
            each(place.map(|it| {
                let place = start + it.start..start + it.end;
                read(&self.memory, place, &mut self.packet);
                &self.packet[..]
            }));
        }
    }
}

/// The program that shows the pictures.
pub struct Viewer {
    link: Link<CameraEvent, CameraRequest>,
    memory: Registers<'static>,
}

impl Viewer {
    pub fn new(channel: Handle, camera: &Camera) -> Result<Viewer, Error> {
        let handle = Handle::memory(MAX_PICTURE as u64)?;
        let memory = Registers::map(&handle)?;
        let mut link = Link::new(channel);
        let modes = camera.modes().into();
        link.give(&CameraEvent::Camera { modes }, handle, Rights::READ)?;
        Ok(Viewer { link, memory })
    }

    pub fn handle(&self) -> &Handle {
        self.link.handle()
    }

    pub fn is_behind(&self) -> bool {
        self.link.is_behind()
    }

    pub fn tell(&mut self, event: Option<CameraEvent>) -> Result<(), Error> {
        event.map_or(Ok(()), |event| self.link.send(&event))
    }

    /// Does what the program wants, and shows it a new picture.
    pub fn serve(
        &mut self,
        camera: &mut Camera,
        bus: &mut dyn Bus,
        now: impl Fn() -> Duration,
    ) -> Result<(), Error> {
        for _ in 0..ROUND {
            let Some((request, _)) = self.link.receive()? else {
                break;
            };
            self.tell(camera.request(request, now(), bus))?;
        }
        let show = |bytes: &[u8]| write(&self.memory, bytes);
        let picture = camera.next(now(), bus, show);
        self.tell(picture)?;
        self.link.flush()
    }
}

/// Room for the pictures of one camera.
pub fn room() -> Result<Picture, Error> {
    let first = Handle::own_memory(MAX_PICTURE)?;
    Ok(Picture::new([first, Handle::own_memory(MAX_PICTURE)?]))
}
