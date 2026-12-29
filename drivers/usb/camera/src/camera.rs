//! Serves the program that shows the pictures. The same for all cameras.

use alloc::{boxed::Box, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    CameraEvent, CameraMode, CameraProblem, CameraRequest, MAX_MODES, STREAM_PACKET, UsbProblem,
};

use crate::{
    model::{Device, Model, Piece, Source},
    picture::Picture,
};

/// Some cameras need a moment for the light before they send.
const PATIENCE: Duration = Duration::from_secs(4);

/// The connection to the camera.
pub trait Bus: Device {
    /// Everything that comes out there arrives from now on.
    fn stream(&mut self, source: &Source) -> Result<(), UsbProblem>;
    /// Ends the stream. The camera is off afterwards.
    fn quiet(&mut self, source: &Source);
}

struct Running {
    mode: u8,
    source: Source,
    /// Bytes since the beginning of what the camera sends in one go.
    used: u32,
    /// Something is missing, so this goes on until the next beginning.
    is_lost: bool,
    /// The program waits for a picture.
    is_wanted: bool,
    /// When a whole picture came, or when it started.
    last: Duration,
}

pub struct Camera {
    model: Box<dyn Model>,
    modes: Vec<CameraMode>,
    picture: Picture,
    running: Option<Running>,
}

impl Camera {
    pub fn new(model: Box<dyn Model>, picture: Picture) -> Camera {
        let mut modes = model.modes();
        modes.truncate(MAX_MODES);
        Camera {
            model,
            modes,
            picture,
            running: None,
        }
    }

    pub fn modes(&self) -> &[CameraMode] {
        &self.modes
    }

    pub fn request(
        &mut self,
        request: CameraRequest,
        now: Duration,
        bus: &mut dyn Bus,
    ) -> Option<CameraEvent> {
        match request {
            CameraRequest::Start { mode } => {
                self.stop(bus);
                let problem = match self.start(mode, now, bus) {
                    Ok(()) => return None,
                    Err(UsbProblem::Crowded) => CameraProblem::Crowded,
                    Err(_) => CameraProblem::Refused,
                };
                Some(CameraEvent::Failed { mode, problem })
            }
            CameraRequest::Next => {
                if let Some(running) = &mut self.running {
                    running.is_wanted = true;
                }
                None
            }
            CameraRequest::Stop => {
                self.stop(bus);
                None
            }
        }
    }

    fn start(&mut self, mode: u8, now: Duration, bus: &mut dyn Bus) -> Result<(), UsbProblem> {
        let about = self.modes.get(usize::from(mode)).ok_or(UsbProblem::Wrong)?;
        self.picture.begin(about);
        let source = self.model.start(bus, mode.into())?;
        if let Err(problem) = bus.stream(&source) {
            self.model.stop(bus);
            return Err(problem);
        }
        self.model.started(bus, mode.into());
        self.running = Some(Running {
            mode,
            source,
            used: 0,
            is_lost: false,
            is_wanted: true,
            last: now,
        });
        Ok(())
    }

    fn stop(&mut self, bus: &mut dyn Bus) {
        if let Some(running) = self.running.take() {
            bus.quiet(&running.source);
            self.model.stop(bus);
        }
    }

    /// The stream ended by itself.
    pub fn broke(&mut self, bus: &mut dyn Bus) -> Option<CameraEvent> {
        let mode = self.running.take()?.mode;
        self.model.stop(bus);
        let problem = CameraProblem::Silent;
        Some(CameraEvent::Failed { mode, problem })
    }

    /// Takes the next packet of the stream, `None` for one that got lost.
    pub fn packet(&mut self, packet: Option<&[u8]>, now: Duration) {
        let Some(running) = &mut self.running else {
            return;
        };
        let Some(bytes) = packet else {
            self.picture.spoil();
            running.is_lost = running.source.payload.is_some();
            return;
        };
        match running.source.payload {
            None => {
                let piece = Piece {
                    bytes,
                    is_first: true,
                    is_last: true,
                };
                self.model.read(piece, &mut self.picture);
            }
            Some(payload) => running.split(bytes, payload, |piece| {
                self.model.read(piece, &mut self.picture);
            }),
        }
        if self.picture.is_ready() {
            running.last = now;
        }
    }

    /// Hands out a picture if the program waits for one, and ends a stream
    /// without pictures.
    pub fn next(
        &mut self,
        now: Duration,
        bus: &mut dyn Bus,
        show: impl FnOnce(&[u8]),
    ) -> Option<CameraEvent> {
        let running = self.running.as_mut()?;
        let mode = running.mode;
        if now.saturating_sub(running.last) >= PATIENCE {
            self.stop(bus);
            let problem = CameraProblem::Silent;
            return Some(CameraEvent::Failed { mode, problem });
        }
        if !running.is_wanted || !self.picture.is_ready() {
            return None;
        }
        running.is_wanted = false;
        let mut length = 0;
        self.picture.take(|bytes| {
            length = bytes.len() as u32;
            show(bytes);
        });
        Some(CameraEvent::Picture { mode, length })
    }

    /// How long nothing has to be done if nothing arrives.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        let running = self.running.as_ref()?;
        Some((running.last + PATIENCE).saturating_sub(now))
    }
}

impl Running {
    /// What the camera sends in one go ends after the agreed length or with a
    /// short packet.
    fn split(&mut self, mut bytes: &[u8], payload: u32, mut read: impl FnMut(Piece)) {
        let is_short = bytes.len() < STREAM_PACKET;
        if core::mem::take(&mut self.is_lost) {
            self.is_lost = !is_short;
            self.used = 0;
            return;
        }
        let payload = if payload == 0 { u32::MAX } else { payload };
        loop {
            let room = (payload - self.used) as usize;
            let (now, rest) = bytes.split_at(room.min(bytes.len()));
            let is_first = self.used == 0;
            self.used += now.len() as u32;
            let is_last = self.used == payload || rest.is_empty() && is_short;
            if !(is_first && now.is_empty()) {
                read(Piece {
                    bytes: now,
                    is_first,
                    is_last,
                });
            }
            if is_last {
                self.used = 0;
            }
            bytes = rest;
            if bytes.is_empty() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests;
