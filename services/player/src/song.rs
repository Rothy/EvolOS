//! One file with music, from its first byte to its last frame.

use crate::{
    Frame,
    file::{File, Parts},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use symphonia::core::{
    codecs::audio::{AudioDecoder, AudioDecoderOptions},
    errors::{Error, SeekErrorKind},
    formats::{FormatOptions, FormatReader, SeekMode, SeekTo, Track, TrackType, probe::Hint},
    io::MediaSourceStream,
    meta::{MetadataOptions, MetadataRevision, StandardTag},
    units::Time,
};

/// Damaged parts in a row that are left out. After more, the rest is no music.
const MOST_DAMAGED: usize = 100;
/// More channels than any room has speakers.
const MOST_CHANNELS: usize = 32;
/// How loud a channel for the middle or for the back is on both sides.
const MIDDLE: f32 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Gone,
    /// It is no music, or it is damaged.
    Unknown,
}

pub struct Song {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    is_gone: Arc<AtomicBool>,
    samples: Vec<f32>,
    /// Milliseconds that nobody wants to hear, because a jump goes further.
    skip: u64,
    pub title: String,
    pub artist: String,
    /// In milliseconds, if the file says it.
    pub length: Option<u64>,
}

pub enum Part {
    Frames { rate: u32, frames: Vec<Frame> },
    End,
}

impl Song {
    pub fn open<P: Parts + 'static>(file: File<P>, ending: &str) -> Result<Self, Problem> {
        let is_gone = file.is_gone();
        let problem = |_| problem(&is_gone);
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        hint.with_extension(ending);
        let mut format = symphonia::default::get_probe()
            .probe(
                &hint,
                stream,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(problem)?;
        let track = format.default_track(TrackType::Audio);
        let track = track.ok_or(Problem::Unknown)?;
        let decoder = decoder(track).map_err(problem)?;
        let (track, length) = (track.id, length(track));
        let (title, artist) = format
            .metadata()
            .skip_to_latest()
            .map(names)
            .unwrap_or_default();
        Ok(Song {
            format,
            decoder,
            track,
            is_gone,
            samples: Vec::new(),
            skip: 0,
            title,
            artist,
            length,
        })
    }

    pub fn next(&mut self) -> Result<Part, Problem> {
        for _ in 0..MOST_DAMAGED {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return self.end(),
                // The file has another part with another sound.
                Err(Error::ResetRequired) => {
                    let track = self.format.default_track(TrackType::Audio);
                    let track = track.ok_or(Problem::Unknown)?;
                    self.track = track.id;
                    self.decoder = decoder(track).map_err(|_| problem(&self.is_gone))?;
                    continue;
                }
                // It ends in the middle of something.
                Err(Error::IoError(_)) => return self.end(),
                Err(Error::DecodeError(_)) => continue,
                Err(_) => return Err(problem(&self.is_gone)),
            };
            if packet.track_id != self.track {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(sound) => {
                    let (rate, channels) = (sound.spec().rate(), sound.num_planes());
                    if rate == 0 || channels == 0 || channels > MOST_CHANNELS {
                        return Err(Problem::Unknown);
                    }
                    sound.copy_to_vec_interleaved(&mut self.samples);
                    let mut frames = self.samples.chunks_exact(channels);
                    let skip = self.skip.saturating_mul(rate.into()) / 1000;
                    if skip >= frames.len() as u64 {
                        self.skip -= (frames.len() as u64 * 1000 / u64::from(rate)).min(self.skip);
                        frames = [].chunks_exact(channels);
                    } else if skip > 0 {
                        self.skip = 0;
                        frames.nth(skip as usize - 1);
                    }
                    let frames = frames.map(to_sides).collect();
                    return Ok(Part::Frames { rate, frames });
                }
                Err(Error::ResetRequired) => self.decoder.reset(),
                Err(Error::DecodeError(_) | Error::IoError(_)) => {}
                Err(_) => return Err(problem(&self.is_gone)),
            }
        }
        Err(problem(&self.is_gone))
    }

    fn end(&self) -> Result<Part, Problem> {
        if self.is_gone.load(Ordering::Relaxed) {
            return Err(Problem::Gone);
        }
        Ok(Part::End)
    }

    /// Goes to a place in milliseconds and returns where it goes on, `None` if
    /// that is behind the end.
    pub fn jump(&mut self, to: u64) -> Result<Option<u64>, Problem> {
        let time = Time::try_from_nanos_u128(u128::from(to) * 1_000_000);
        let wanted = to;
        let to = SeekTo::Time {
            time: time.ok_or(Problem::Unknown)?,
            track_id: Some(self.track),
        };
        // In a long MP3, the exact way would read all that comes before.
        let result = self.format.seek(SeekMode::Coarse, to);
        self.decoder.reset();
        self.skip = 0;
        match result {
            Ok(place) => {
                let tracks = self.format.tracks().iter();
                let mut its = tracks.filter(|track| track.id == place.track_id);
                let base = its.next().and_then(|track| track.time_base);
                let time = base.and_then(|base| base.calc_time(place.actual_ts));
                let place = time.map_or(wanted, |time| in_ms(&time));
                self.skip = wanted.saturating_sub(place);
                Ok(Some(place.max(wanted)))
            }
            Err(Error::SeekError(SeekErrorKind::OutOfRange)) => Ok(None),
            Err(Error::IoError(_)) if !self.is_gone.load(Ordering::Relaxed) => Ok(None),
            Err(_) => Err(problem(&self.is_gone)),
        }
    }
}

fn problem(is_gone: &AtomicBool) -> Problem {
    if is_gone.load(Ordering::Relaxed) {
        Problem::Gone
    } else {
        Problem::Unknown
    }
}

fn decoder(track: &Track) -> Result<Box<dyn AudioDecoder>, Error> {
    let codec = track.codec_params.as_ref().and_then(|codec| codec.audio());
    let codec = codec.ok_or(Error::Unsupported("no sound"))?;
    symphonia::default::get_codecs().make_audio_decoder(codec, &AudioDecoderOptions::default())
}

fn length(track: &Track) -> Option<u64> {
    let time = track.time_base?.calc_duration(track.duration?)?;
    Some(in_ms(&time)).filter(|length| *length > 0)
}

fn in_ms(time: &Time) -> u64 {
    time.as_millis().clamp(0, u64::MAX.into()) as u64
}

fn names(about: &MetadataRevision) -> (String, String) {
    let tags = about.media.tags.iter();
    let tags = tags.chain(about.per_track.iter().flat_map(|it| &it.metadata.tags));
    let (mut title, mut artist) = (String::new(), String::new());
    for tag in tags.filter_map(|tag| tag.std.as_ref()) {
        match tag {
            StandardTag::TrackTitle(text) if title.is_empty() => title = text.to_string(),
            StandardTag::Artist(text) if artist.is_empty() => artist = text.to_string(),
            _ => {}
        }
    }
    (title, artist)
}

/// One frame of any number of channels. The first two are left and right.
/// Others follow in pairs, after the middle and the one for deep sound.
fn to_sides(frame: &[f32]) -> Frame {
    match *frame {
        [] => [0.0; 2],
        [one] => [one; 2],
        [left, right] => [left, right],
        [left, right, middle, ref rest @ ..] => {
            // The one for deep sound is only for a special speaker.
            let pairs = rest.get(1..).unwrap_or_default();
            let back = |side: usize| pairs.iter().skip(side).step_by(2).sum::<f32>();
            let scale = 1.0 / (1.0 + MIDDLE + MIDDLE * (pairs.len() as f32 / 2.0).ceil());
            [
                (left + MIDDLE * (middle + back(0))) * scale,
                (right + MIDDLE * (middle + back(1))) * scale,
            ]
        }
    }
}
