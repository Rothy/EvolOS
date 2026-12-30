//! Cuts a screen into tiles, sends those that have changed, and puts them together again
//! on the other side.
//!
//! [`Sender`] trusts the copy of its own screen and nothing that the other side says.
//! [`Receiver`] trusts nothing at all: a tile has its place, comes once for a picture and
//! has exactly as many points as it has to have. Everything else ends the session.

use alloc::{boxed::Box, collections::VecDeque, vec, vec::Vec};
use blake2::{Blake2b, Digest, digest::consts::U16};
use core::{
    mem::{swap, take},
    time::Duration,
};
use evolos_protocol::{Area, Scene};
use evolos_secure::Error;
use miniz_oxide::{
    DataFormat,
    deflate::{
        CompressionLevel,
        core::{CompressorOxide, TDEFLFlush, TDEFLStatus, compress},
    },
    inflate::{
        TINFLStatus,
        core::{
            DecompressorOxide, decompress,
            inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF as WHOLE,
        },
    },
};

use crate::{
    MAX_HEIGHT, MAX_RECORD, MAX_TILE, MAX_WIDTH, TILE, ToLooker, ToShown,
    flow::Flow,
    moved::{Moved, is_newer},
};

/// Red, green and blue.
pub type Point = [u8; 3];
/// Two screens differ if their tiles differ in this. A web page chooses what is on the
/// screen, so it must not find two pictures with the same one.
type Mark = [u8; 16];

/// Room for each message that is no tile, with everything around it.
const SMALL: usize = 64;
/// Between two places of the pointer.
const POINTER: Duration = Duration::from_millis(20);
/// Pictures of which the scene is still known. While something moves, a person can be
/// dozens of them behind.
const KNOWN: usize = 256;

/// How a screen is cut. At the right and at the lower edge, tiles are smaller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    width: usize,
    height: usize,
}

impl Grid {
    /// Nothing for a screen that is empty or too large.
    pub fn new(width: u32, height: u32) -> Option<Grid> {
        let fits = |size: u32, most: u16| (1..=u32::from(most)).contains(&size);
        (fits(width, MAX_WIDTH) && fits(height, MAX_HEIGHT)).then_some(Grid {
            width: width as usize,
            height: height as usize,
        })
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    fn points(&self) -> usize {
        self.width * self.height
    }

    fn columns(&self) -> usize {
        self.width.div_ceil(TILE)
    }

    fn tiles(&self) -> usize {
        self.columns() * self.height.div_ceil(TILE)
    }

    /// Where this tile is. Its place has to be one of this screen.
    pub fn tile(&self, place: usize) -> Area {
        let (x, y) = (place % self.columns() * TILE, place / self.columns() * TILE);
        Area {
            x: x as u32,
            y: y as u32,
            width: TILE.min(self.width - x) as u32,
            height: TILE.min(self.height - y) as u32,
        }
    }

    /// The first point of each line of a tile, and how many it has.
    fn lines(&self, place: usize) -> (impl Iterator<Item = usize> + use<>, usize) {
        let area = self.tile(place);
        let (width, x) = (self.width, area.x as usize);
        let rows = area.y as usize..area.bottom() as usize;
        (rows.map(move |y| y * width + x), area.width as usize)
    }

    /// The place of the tile with this point, and of the nearest one outside.
    fn tile_at(&self, (x, y): (u32, u32)) -> usize {
        let inside = |place: u32, size: usize| (place as usize).min(size - 1) / TILE;
        inside(y, self.height) * self.columns() + inside(x, self.width)
    }

    /// The tiles that this area touches. What is outside does not count.
    fn touched(&self, area: Area) -> impl Iterator<Item = usize> + use<> {
        let span = |start: u32, end: u32, size: usize| {
            let (start, end) = (start as usize, (end as usize).min(size));
            if start < end {
                start / TILE..end.div_ceil(TILE)
            } else {
                0..0
            }
        };
        let columns = span(area.x, area.right(), self.width);
        let count = self.columns();
        span(area.y, area.bottom(), self.height)
            .flat_map(move |row| columns.clone().map(move |column| row * count + column))
    }
}

/// What [`Sender::next`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Goes to the other side. Then comes [`Sender::sent`].
    Say(ToLooker),
    /// It looked at a tile, and there may be more to do.
    Again,
    /// There is nothing to do until something changes, or until [`Sender::rest`].
    Nothing,
}

/// A picture on its way, tile by tile.
struct Batch {
    /// What the person saw when it began. The tiles can be newer, never older.
    scene: Scene,
    /// All tiles before this one are done.
    next: usize,
    has_tiles: bool,
}

/// At the computer that is shown: decides what leaves, and when.
pub struct Sender {
    grid: Grid,
    has_begun: bool,
    /// Which tiles the other side has, also those that are on their way.
    marks: Vec<Option<Mark>>,
    /// Has to be looked at for the picture on its way, and for the one after it.
    now: Vec<bool>,
    later: Vec<bool>,
    batch: Option<Batch>,
    /// `None` until the display has said something.
    scene: Option<Scene>,
    sent_scene: Option<Scene>,
    /// The scenes of the last pictures, the oldest first. One with parts of two scenes has
    /// none.
    scenes: VecDeque<(u32, Scene)>,
    moved: Moved,
    /// The tile below the pointer from far away as it was when somebody last looked, and
    /// whether there may be something new.
    below: Option<Mark>,
    is_below_new: bool,
    /// The newest place that did not leave yet.
    pointer: Option<(u16, u16)>,
    pointer_left: Option<Duration>,
    flow: Flow,
    line: [u32; TILE],
    points: Vec<u8>,
    packer: Packer,
}

impl Sender {
    pub fn new(grid: Grid) -> Sender {
        let tiles = grid.tiles();
        Sender {
            grid,
            has_begun: false,
            marks: vec![None; tiles],
            now: vec![false; tiles],
            later: vec![true; tiles],
            batch: None,
            scene: None,
            sent_scene: None,
            scenes: VecDeque::with_capacity(KNOWN),
            moved: Moved::new(tiles),
            below: None,
            is_below_new: false,
            pointer: None,
            pointer_left: None,
            flow: Flow::default(),
            line: [0; TILE],
            points: Vec::with_capacity(3 * TILE * TILE),
            packer: Packer::new(),
        }
    }

    /// This part of the screen is new, and belongs to this scene.
    pub fn drawn(&mut self, area: Area, scene: Scene, now: Duration) {
        for place in self.grid.touched(area) {
            self.later[place] = true;
            self.moved.drawn(place, now);
            self.is_below_new |= self.moved.watched() == Some(place);
        }
        self.scene = Some(scene);
    }

    pub fn pointer(&mut self, x: u32, y: u32) {
        let inside = |place: u32, size: usize| place.min(size as u32 - 1) as u16;
        let (width, height) = self.grid.size();
        self.pointer = Some((inside(x, width), inside(y, height)));
    }

    /// Takes what the other side confirms. Fails if it makes no sense.
    pub fn hear(&mut self, message: &ToShown, now: Duration) -> Result<(), Error> {
        match message {
            ToShown::Came(total) => self.flow.came(*total, now),
            ToShown::Shown(number) => self.flow.shown(*number),
            ToShown::Alive | ToShown::Bye(_) | ToShown::Hand { .. } => Ok(()),
        }
    }

    /// Whether the picture with this number has left. 0 stands for none.
    pub fn has_sent(&self, picture: u32) -> bool {
        !is_newer(picture, self.flow.last_picture())
    }

    /// The scene of that picture. It has the number 0 if nobody knows it any more, and if the
    /// scene changed while the picture left: then the person saw parts of both.
    pub fn scene_of(&self, picture: u32) -> Scene {
        let mut scenes = self.scenes.iter();
        let found = scenes.find(|(number, _)| *number == picture);
        found.map_or(Scene::default(), |(_, scene)| *scene)
    }

    /// The pointer of the person far away is at this place of the screen now.
    pub fn point(&mut self, x: u32, y: u32, now: Duration) {
        let tile = self.grid.tile_at((x, y));
        if self.moved.point((x, y), tile, now) {
            self.below = self.marks[tile];
            self.is_below_new = self.now[tile] || self.later[tile];
        }
    }

    /// Looks at the tile below that pointer, if there may be something new. On a slow line,
    /// it would wait for long until it leaves, and nobody would know when it changed. So ask
    /// after each [`Sender::drawn`]. `copy` is the one of [`Sender::next`].
    pub fn watch(&mut self, copy: impl FnMut(usize, &mut [u32])) {
        if let Some(tile) = self.moved.watched()
            && take(&mut self.is_below_new)
        {
            let mark = self.read(tile, copy);
            if self.below != Some(mark) {
                self.below = Some(mark);
                self.moved.changed(tile, self.moved.last_drawn(tile));
            }
            if self.marks[tile] == self.below {
                self.moved.is_back(tile);
            }
        }
    }

    /// Whether the tile at this place changed all of a sudden after this picture. Only after
    /// [`Sender::watch`].
    pub fn has_moved(&self, x: u32, y: u32, picture: u32) -> bool {
        self.moved.since(self.grid.tile_at((x, y)), picture)
    }

    /// Something has left. `total` is what [`crate::Talk::sent`] says.
    pub fn sent(&mut self, total: u32, now: Duration) {
        self.flow.sent(total, now);
    }

    /// One small step: at most one tile. `copy` reads points of the screen as 0x00RRGGBB,
    /// from the one with this number on.
    pub fn next(&mut self, now: Duration, copy: impl FnMut(usize, &mut [u32])) -> Step {
        if !self.has_begun {
            self.has_begun = true;
            return Step::Say(ToLooker::Screen {
                width: self.grid.width as u16,
                height: self.grid.height as u16,
            });
        }
        if self.pointer_rest(now) == Some(Duration::ZERO)
            && self.flow.has_room(SMALL)
            && let Some((x, y)) = self.pointer.take()
        {
            self.pointer_left = Some(now);
            return Step::Say(ToLooker::Pointer { x, y });
        }
        self.begin();
        let Some(batch) = &mut self.batch else {
            return Step::Nothing;
        };
        let rest = &self.now[batch.next..];
        if let Some(place) = rest.iter().position(|is_new| *is_new) {
            let place = batch.next + place;
            if !self.flow.has_room(2 + MAX_RECORD) {
                return Step::Nothing;
            }
            self.now[place] = false;
            batch.next = place + 1;
            return self.look(place, now, copy);
        }
        let (scene, has_tiles) = (batch.scene, batch.has_tiles);
        if has_tiles || self.sent_scene != Some(scene) {
            if !self.flow.has_room(SMALL) {
                return Step::Nothing;
            }
            self.batch = None;
            self.sent_scene = Some(scene);
            let number = self.flow.next_picture();
            if self.scenes.len() == KNOWN {
                self.scenes.pop_front();
            }
            let is_mixed = has_tiles && self.scene != Some(scene);
            let seen = if is_mixed { Scene::default() } else { scene };
            self.scenes.push_back((number, seen));
            return Step::Say(ToLooker::Picture { number, scene });
        }
        // Nothing was new after all.
        self.batch = None;
        Step::Again
    }

    /// What changes from now on belongs to the picture after this one. So each picture
    /// has an end, also while something moves all the time.
    fn begin(&mut self) {
        let Some(scene) = self.scene else {
            return;
        };
        let is_new = self.sent_scene != Some(scene) || self.later.contains(&true);
        if self.batch.is_none() && is_new && self.flow.may_begin() {
            swap(&mut self.now, &mut self.later);
            self.batch = Some(Batch {
                scene,
                next: 0,
                has_tiles: false,
            });
        }
    }

    /// Reads the tile once, so its mark belongs to what leaves, even if somebody draws
    /// there at this moment.
    fn look(&mut self, place: usize, now: Duration, copy: impl FnMut(usize, &mut [u32])) -> Step {
        let mark = self.read(place, copy);
        if self.marks[place] == Some(mark) {
            self.moved.is_back(place);
            return Step::Again;
        }
        if self.moved.watched() != Some(place) {
            self.moved.changed(place, self.moved.last_drawn(place));
        } else if self.below != Some(mark) {
            // It was still the same a moment ago.
            self.below = Some(mark);
            self.moved.changed(place, now);
        }
        let number = self.flow.last_picture().wrapping_add(1);
        self.moved.leaves(place, number);
        self.marks[place] = Some(mark);
        if let Some(batch) = &mut self.batch {
            batch.has_tiles = true;
        }
        Step::Say(ToLooker::Tile {
            place: place as u16,
            data: self.packer.pack(&self.points),
        })
    }

    fn read(&mut self, place: usize, mut copy: impl FnMut(usize, &mut [u32])) -> Mark {
        self.points.clear();
        let (lines, width) = self.grid.lines(place);
        let line = &mut self.line[..width];
        for start in lines {
            copy(start, line);
            let points = line.iter().flat_map(|point| {
                let [_, red, green, blue] = point.to_be_bytes();
                [red, green, blue]
            });
            self.points.extend(points);
        }
        Blake2b::<U16>::digest(&self.points).into()
    }

    /// How long [`Sender::next`] may wait after [`Step::Nothing`] if nothing happens.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        self.pointer_rest(now).filter(|_| self.flow.has_room(SMALL))
    }

    fn pointer_rest(&self, now: Duration) -> Option<Duration> {
        self.pointer?;
        let next = self.pointer_left.map_or(now, |left| left + POINTER);
        Some(next.saturating_sub(now))
    }
}

/// Keeps its memory between two tiles, because it is large.
struct Packer(Box<CompressorOxide>);

impl Packer {
    fn new() -> Packer {
        let (format, level) = (DataFormat::Raw, CompressionLevel::BestSpeed);
        Packer(Box::new(CompressorOxide::with_format_and_level(
            format, level,
        )))
    }

    fn pack(&mut self, points: &[u8]) -> Vec<u8> {
        self.0.reset();
        let mut packed = vec![0; MAX_TILE];
        let (status, read, length) = compress(&mut self.0, points, &mut packed, TDEFLFlush::Finish);
        if status == TDEFLStatus::Done && read == points.len() {
            packed.truncate(length);
            return packed;
        }
        stored(points)
    }
}

/// One block that is not packed. A tile always has room for it.
fn stored(points: &[u8]) -> Vec<u8> {
    let length = points.len() as u16;
    let lengths = [length.to_le_bytes(), (!length).to_le_bytes()];
    [&[1], lengths.as_flattened(), points].concat()
}

/// What [`Receiver::take`] heard.
#[derive(Debug, PartialEq, Eq)]
pub enum News {
    /// Nothing that can be seen.
    Nothing,
    /// The size is known, and everything is black so far.
    Screen,
    /// These tiles are new, and may be shown.
    Picture(Vec<u16>),
    Pointer,
}

/// At the computer that looks: the last whole picture, and the next one as far as it is
/// there. Nothing in here grows with what the other side says.
#[derive(Default)]
pub struct Receiver {
    screen: Option<Screen>,
}

pub struct Screen {
    grid: Grid,
    points: Vec<Point>,
    number: u32,
    scene: Scene,
    pointer: Option<(u16, u16)>,
    /// Only the tiles in `places` are newer than `points`.
    next: Vec<Point>,
    places: Vec<u16>,
    is_there: Vec<bool>,
    unpacked: Vec<u8>,
    unpacker: Box<DecompressorOxide>,
}

impl Receiver {
    /// `None` until its size is known.
    pub fn screen(&self) -> Option<&Screen> {
        self.screen.as_ref()
    }

    /// After an error, the session is over. What [`Receiver::screen`] shows stays as it
    /// was before.
    pub fn take(&mut self, message: ToLooker) -> Result<News, Error> {
        match (message, &mut self.screen) {
            (
                ToLooker::Alive
                | ToLooker::Bye(_)
                | ToLooker::Took(_)
                | ToLooker::Missed(_)
                | ToLooker::HandThere(_),
                _,
            ) => Ok(News::Nothing),
            (ToLooker::Screen { width, height }, None) => {
                self.screen = Some(Screen::new(width, height)?);
                Ok(News::Screen)
            }
            (ToLooker::Tile { place, data }, Some(screen)) => screen.tile(place, &data),
            (ToLooker::Picture { number, scene }, Some(screen)) => screen.picture(number, scene),
            (ToLooker::Pointer { x, y }, Some(screen)) => screen.point(x, y),
            _ => Err(Error::Broken),
        }
    }
}

impl Screen {
    fn new(width: u16, height: u16) -> Result<Screen, Error> {
        let grid = Grid::new(width.into(), height.into()).ok_or(Error::Broken)?;
        Ok(Screen {
            points: black(grid.points())?,
            next: black(grid.points())?,
            number: 0,
            scene: Scene::default(),
            pointer: None,
            places: Vec::with_capacity(grid.tiles()),
            is_there: vec![false; grid.tiles()],
            unpacked: vec![0; 3 * TILE * TILE],
            unpacker: Box::default(),
            grid,
        })
    }

    fn tile(&mut self, place: u16, data: &[u8]) -> Result<News, Error> {
        let index = usize::from(place);
        if self.is_there.get(index) != Some(&false) || data.len() > MAX_TILE {
            return Err(Error::Broken);
        }
        let (lines, width) = self.grid.lines(index);
        let area = self.grid.tile(index);
        let unpacked = &mut self.unpacked[..3 * width * area.height as usize];
        self.unpacker.init();
        let done = decompress(&mut self.unpacker, data, unpacked, 0, WHOLE);
        // Neither less nor more, and nothing behind it.
        if done != (TINFLStatus::Done, data.len(), unpacked.len()) {
            return Err(Error::Broken);
        }
        let (points, _) = unpacked.as_chunks();
        for (start, line) in lines.zip(points.chunks_exact(width)) {
            self.next[start..][..width].copy_from_slice(line);
        }
        self.is_there[index] = true;
        self.places.push(place);
        Ok(News::Nothing)
    }

    fn picture(&mut self, number: u32, scene: Scene) -> Result<News, Error> {
        if number != self.number.wrapping_add(1) {
            return Err(Error::Broken);
        }
        (self.number, self.scene) = (number, scene);
        for place in &self.places {
            let place = usize::from(*place);
            self.is_there[place] = false;
            let (lines, width) = self.grid.lines(place);
            for start in lines {
                let line = start..start + width;
                self.points[line.clone()].copy_from_slice(&self.next[line]);
            }
        }
        Ok(News::Picture(take(&mut self.places)))
    }

    fn point(&mut self, x: u16, y: u16) -> Result<News, Error> {
        if usize::from(x) >= self.grid.width || usize::from(y) >= self.grid.height {
            return Err(Error::Broken);
        }
        self.pointer = Some((x, y));
        Ok(News::Pointer)
    }

    pub fn grid(&self) -> Grid {
        self.grid
    }

    /// One line of the last whole picture.
    pub fn line(&self, y: usize) -> &[Point] {
        &self.points[y * self.grid.width..][..self.grid.width]
    }

    /// The number of the last whole picture. 0: there is none yet.
    pub fn number(&self) -> u32 {
        self.number
    }

    /// What the person there could answer in this picture.
    pub fn scene(&self) -> Scene {
        self.scene
    }

    /// Where the pointer is there, if it has one.
    pub fn pointer(&self) -> Option<(u16, u16)> {
        self.pointer
    }
}

/// The other side chooses the size, so too little memory is no reason to crash.
fn black(points: usize) -> Result<Vec<Point>, Error> {
    let mut all = Vec::new();
    all.try_reserve_exact(points).map_err(|_| Error::Broken)?;
    all.resize(points, [0; 3]);
    Ok(all)
}

#[cfg(test)]
mod tests;
