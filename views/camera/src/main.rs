//! Shows one camera in a cell. It has no rights, only a channel to the program
//! with the window and one to the camera.
#![no_std]
#![no_main]

use core::{slice, time::Duration};

use evolos_cell::{Handle, Registers, api::Error, log, wait};
use evolos_protocol::{
    CameraEvent, CameraRequest, FromManager, FromView, Link, MANAGER, ROUND, Service, ToManager,
    ToView, VERSION,
};
use evolos_viewer::Viewer;

type Program = Link<FromView, ToView>;
type Camera = Link<CameraRequest, CameraEvent>;

/// While the other side does not read.
const RETRY: Duration = Duration::from_millis(1);

// A picture as it came, its points and what the decoder needs.
evolos_cell::main!(show, heap: 24 << 20);

/// Waits for both connections. The manager gives nothing else.
fn connect() -> (Program, Camera) {
    let mut manager: Link<ToManager, FromManager> = Link::new(Handle::given(MANAGER));
    let (mut program, mut camera) = (None, None);
    loop {
        match manager.receive().expect("the manager is gone") {
            Some((FromManager::Connect { service, version }, Some(channel)))
                if version == VERSION =>
            {
                match service {
                    Service::View => program = Some(channel),
                    Service::Camera => camera = Some(channel),
                    _ => {}
                }
            }
            Some(_) => {}
            None => {
                let _ = wait(&[manager.handle()], None);
            }
        }
        if let (Some(_), Some(_)) = (&program, &camera) {
            break;
        }
    }
    let program = program.expect("it is there");
    let camera = camera.expect("it is there");
    (Link::new(program), Link::new(camera))
}

fn map(memory: &Handle) -> Result<&'static mut [u32], Error> {
    let points = memory.size()? as usize / size_of::<u32>();
    let start = memory.map(true)?;
    // SAFETY: Mapped until the cell ends, and all bytes are valid numbers. The
    // program only looks at them after `Drawn`, and nothing changes until `Shown`.
    Ok(unsafe { slice::from_raw_parts_mut(start.cast(), points) })
}

/// Copies whole words, because both sides see this memory.
fn copy(memory: Option<&Registers>, target: &mut [u8]) {
    let Some(memory) = memory else {
        return target.fill(0);
    };
    for (index, bytes) in target.chunks_mut(8).enumerate() {
        let word = memory.read::<u64>(index * 8).to_le_bytes();
        bytes.copy_from_slice(&word[..bytes.len()]);
    }
}

struct Cell {
    viewer: Viewer,
    program: Program,
    window: &'static mut [u32],
    /// `None` after it is gone.
    camera: Option<Camera>,
    pictures: Option<Registers<'static>>,
}

impl Cell {
    fn look_at_camera(&mut self) -> Result<(), Error> {
        let Some(camera) = &mut self.camera else {
            return Ok(());
        };
        for _ in 0..ROUND {
            let Some((event, memory)) = camera.receive()? else {
                break;
            };
            if let (CameraEvent::Camera { .. }, Some(memory)) = (&event, memory) {
                self.pictures = Some(Registers::map_to_read(&memory)?);
            }
            self.viewer.camera(event);
        }
        Ok(())
    }

    fn ask_camera(&mut self) -> Result<(), Error> {
        let Some(camera) = &mut self.camera else {
            while self.viewer.next_request().is_some() {}
            return Ok(());
        };
        camera.flush()?;
        while !camera.is_behind()
            && let Some(request) = self.viewer.next_request()
        {
            camera.send(&request)?;
        }
        Ok(())
    }

    /// Only the program with the window can end the view.
    fn round(&mut self) -> Result<(), Error> {
        for _ in 0..ROUND {
            let Some((event, handle)) = self.program.receive()? else {
                break;
            };
            if let (ToView::Size { .. }, Some(new)) = (&event, handle) {
                self.window = map(&new)?;
            }
            self.viewer.take(event);
        }
        if self.look_at_camera().is_err() {
            self.lose_camera();
        }
        let pictures = self.pictures.as_ref();
        self.viewer
            .draw(self.window, |target| copy(pictures, target));
        if self.ask_camera().is_err() {
            self.lose_camera();
        }
        self.program.flush()?;
        while !self.program.is_behind()
            && let Some(message) = self.viewer.next_message()
        {
            self.program.send(&message)?;
        }
        self.rest()
    }

    fn lose_camera(&mut self) {
        self.camera = None;
        self.viewer.camera_is_gone();
    }

    fn rest(&self) -> Result<(), Error> {
        let is_behind =
            self.program.is_behind() || self.camera.as_ref().is_some_and(Link::is_behind);
        let limit = is_behind.then_some(RETRY);
        let result = match &self.camera {
            Some(camera) => wait(&[self.program.handle(), camera.handle()], limit),
            None => wait(&[self.program.handle()], limit),
        };
        match result {
            Ok(_) | Err(Error::TimedOut) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

fn show() {
    let (program, camera) = connect();
    let mut cell = Cell {
        viewer: Viewer::default(),
        program,
        window: &mut [],
        camera: Some(camera),
        pictures: None,
    };
    let error = loop {
        if let Err(error) = cell.round() {
            break error;
        }
    };
    log!("the program with the window is gone: {error:?}");
}
