//! What the view does with the messages of the program and of the camera.

use alloc::{collections::VecDeque, vec::Vec};
use evolos_elements::{
    fit::{Fit, place, surround},
    style::GROUND,
};
use evolos_protocol::{
    Area, CameraEvent, CameraMode, CameraProblem, CameraRequest, FromView, MAX_PICTURE, MAX_VIEW,
    ToView,
};

use crate::{choice::in_order, picture::Picture};

const ENGINE: &str = concat!("EvolOS camera ", env!("CARGO_PKG_VERSION"));
/// How many modes may stay without a picture before the view gives up.
const MOST_SILENT: u8 = 3;
/// How many pictures in a row may be broken.
const MOST_BROKEN: u8 = 10;

const FOR_THE_AI: &str = "The live picture of a camera. Only the person sees it.";
const UNKNOWN: &str = "EvolOS does not understand the pictures of this camera.";
const GONE: &str = "The camera has stopped. Check whether it is plugged in.";
const REFUSED: &str = "The camera did not start.";
const CROWDED: &str = "This port has no room for the picture. Plug the camera into another one.";
const SILENT: &str = "No picture comes from the camera. Unplug it and plug it in again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The camera has not said anything yet.
    Waiting,
    Off,
    /// With this mode.
    On(u8),
    Over,
}

pub struct Viewer {
    stage: Stage,
    modes: Vec<CameraMode>,
    /// The modes that did not fail, the best one last.
    left: Vec<u8>,
    silent: u8,
    broken: u8,
    /// Bytes of the picture that is in the memory of the camera.
    arrived: Option<usize>,
    bytes: Vec<u8>,
    picture: Option<Picture>,
    size: (usize, usize),
    is_visible: bool,
    /// The program looks at the memory.
    is_busy: bool,
    /// The memory does not show what it should.
    is_changed: bool,
    has_drawn: bool,
    says: VecDeque<FromView>,
    asks: VecDeque<CameraRequest>,
}

impl Default for Viewer {
    fn default() -> Viewer {
        Viewer {
            stage: Stage::Waiting,
            modes: Vec::new(),
            left: Vec::new(),
            silent: 0,
            broken: 0,
            arrived: None,
            bytes: Vec::new(),
            picture: None,
            size: (0, 0),
            is_visible: false,
            is_busy: false,
            is_changed: false,
            has_drawn: false,
            says: VecDeque::from([FromView::Engine(ENGINE.into())]),
            asks: VecDeque::new(),
        }
    }
}

impl Viewer {
    /// Takes a message of the program with the window.
    pub fn take(&mut self, event: ToView) {
        match event {
            ToView::Size { width, height } => {
                self.size = (width.min(MAX_VIEW) as usize, height.min(MAX_VIEW) as usize);
                (self.is_busy, self.is_changed) = (false, true);
            }
            ToView::Shown => self.is_busy = false,
            ToView::Visible(is_visible) => {
                self.is_visible = is_visible;
                if is_visible {
                    self.start();
                } else {
                    self.stop();
                }
            }
            ToView::Check(number) => self.says.push_front(FromView::Alive(number)),
            ToView::Key { key, .. } => self.says.push_back(FromView::Unused(key)),
            ToView::Read => {
                let text = FromView::Text(FOR_THE_AI.into());
                self.says.extend([text, FromView::WasRead]);
            }
            ToView::Use { .. } => self.says.push_back(FromView::Used {
                is_done: false,
                text: FOR_THE_AI.into(),
            }),
            _ => {}
        }
    }

    /// Takes a message of the camera.
    pub fn camera(&mut self, event: CameraEvent) {
        match event {
            CameraEvent::Camera { modes } => {
                if self.stage != Stage::Waiting {
                    return;
                }
                self.left = in_order(&modes);
                self.modes = modes;
                if self.left.is_empty() {
                    return self.end(UNKNOWN);
                }
                self.stage = Stage::Off;
                self.start();
            }
            CameraEvent::Picture { mode, length } => {
                if self.stage == Stage::On(mode) {
                    self.arrived = Some(length as usize);
                }
            }
            CameraEvent::Failed { mode, problem } => {
                if self.stage == Stage::On(mode) {
                    self.fail(problem);
                }
            }
        }
    }

    pub fn camera_is_gone(&mut self) {
        if self.stage != Stage::Over {
            self.end(GONE);
        }
    }

    fn start(&mut self) {
        if let (Stage::Off, true, Some(mode)) = (self.stage, self.is_visible, self.left.last()) {
            self.stage = Stage::On(*mode);
            self.asks.push_back(CameraRequest::Start { mode: *mode });
        }
    }

    fn stop(&mut self) {
        if let Stage::On(_) = self.stage {
            self.stage = Stage::Off;
            self.asks.push_back(CameraRequest::Stop);
        }
        self.forget();
    }

    /// Nothing of the last picture stays, not even on the screen.
    fn forget(&mut self) {
        (self.arrived, self.picture) = (None, None);
        self.bytes = Vec::new();
        self.is_changed = true;
        self.broken = 0;
    }

    fn end(&mut self, problem: &str) {
        self.stop();
        self.stage = Stage::Over;
        self.says.push_back(FromView::Problem(problem.into()));
    }

    /// Goes on with the next mode.
    fn fail(&mut self, problem: CameraProblem) {
        self.stage = Stage::Off;
        self.forget();
        self.left.pop();
        if problem == CameraProblem::Silent {
            self.silent += 1;
        }
        if self.left.is_empty() || self.silent == MOST_SILENT {
            return self.end(match problem {
                CameraProblem::Refused => REFUSED,
                CameraProblem::Crowded => CROWDED,
                CameraProblem::Silent => SILENT,
            });
        }
        self.start();
    }

    /// Reads the picture that arrived, if there is one. `copy` fills the bytes
    /// from the memory of the camera.
    fn read(&mut self, copy: impl FnOnce(&mut [u8])) {
        let (Stage::On(mode), Some(length)) = (self.stage, self.arrived.take()) else {
            return;
        };
        let Some(kind) = self.modes.get(usize::from(mode)) else {
            return;
        };
        self.bytes.resize(length.min(MAX_PICTURE), 0);
        copy(&mut self.bytes);
        let picture = self.picture.get_or_insert_default();
        if picture.read(kind, &self.bytes) {
            (self.broken, self.silent) = (0, 0);
            self.is_changed = true;
            self.asks.push_back(CameraRequest::Next);
            return;
        }
        // It may be half a picture now.
        self.picture = None;
        self.broken += 1;
        if self.broken < MOST_BROKEN {
            self.asks.push_back(CameraRequest::Next);
        } else {
            self.asks.push_back(CameraRequest::Stop);
            self.fail(CameraProblem::Silent);
        }
    }

    /// Draws into the memory that the program shows, if something is new.
    pub fn draw(&mut self, memory: &mut [u32], copy: impl FnOnce(&mut [u8])) {
        let (width, height) = self.size;
        let points = width * height;
        if !self.is_visible || self.is_busy || points == 0 || memory.len() < points {
            return;
        }
        self.read(copy);
        if !self.is_changed {
            return;
        }
        let window = &mut memory[..points];
        let area = Area {
            x: 0,
            y: 0,
            width: width as u32,
            height: height as u32,
        };
        match &self.picture {
            Some(picture) => {
                let size = (picture.width, picture.height);
                let fit = Fit::new(size, place(size, self.size));
                surround(fit.area(), window, width, GROUND);
                let line = |y| picture.line(y);
                fit.draw(line, |it| u32::from_le_bytes(*it), window, width, area);
            }
            None if self.has_drawn => window.fill(GROUND),
            None => return,
        }
        (self.is_changed, self.is_busy, self.has_drawn) = (false, true, true);
        self.says.push_back(FromView::Drawn {
            width: area.width,
            height: area.height,
            area,
        });
    }

    /// The next message to the program with the window.
    pub fn next_message(&mut self) -> Option<FromView> {
        self.says.pop_front()
    }

    /// The next message to the camera.
    pub fn next_request(&mut self) -> Option<CameraRequest> {
        self.asks.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::tests::{JPEG, mode};
    use evolos_protocol::{
        Key,
        PictureFormat::{Jpeg, Yuy2},
    };

    const SIZE: ToView = ToView::Size {
        width: 48,
        height: 32,
    };
    const NOTHING: u32 = 0xBAD;

    struct Test {
        viewer: Viewer,
        memory: Vec<u32>,
    }

    impl Test {
        /// A view with this camera that somebody sees.
        fn new(modes: &[CameraMode]) -> Test {
            let mut test = Test {
                viewer: Viewer::default(),
                memory: vec![NOTHING; 48 * 32],
            };
            let events = [SIZE, ToView::Visible(true)];
            events.into_iter().for_each(|event| test.viewer.take(event));
            assert_eq!(test.asked(), [], "the camera is not there yet");
            let modes = modes.into();
            test.viewer.camera(CameraEvent::Camera { modes });
            test
        }

        fn asked(&mut self) -> Vec<CameraRequest> {
            core::iter::from_fn(|| self.viewer.next_request()).collect()
        }

        fn said(&mut self) -> Vec<FromView> {
            core::iter::from_fn(|| self.viewer.next_message()).collect()
        }

        fn draw(&mut self, bytes: &[u8]) {
            let copy = |target: &mut [u8]| target.copy_from_slice(&bytes[..target.len()]);
            self.viewer.draw(&mut self.memory, copy);
        }

        /// The camera sends this picture.
        fn picture(&mut self, mode: u8, bytes: &[u8]) {
            let length = bytes.len() as u32;
            self.viewer.camera(CameraEvent::Picture { mode, length });
            self.draw(bytes);
        }

        fn fail(&mut self, mode: u8, problem: CameraProblem) {
            self.viewer.camera(CameraEvent::Failed { mode, problem });
        }

        fn problem(&mut self) -> Option<String> {
            self.said().into_iter().find_map(|message| match message {
                FromView::Problem(problem) => Some(problem),
                _ => None,
            })
        }

        fn has_drawn(&mut self) -> bool {
            let is_drawn = |message: &FromView| matches!(message, FromView::Drawn { .. });
            self.said().iter().any(is_drawn)
        }
    }

    fn start(mode: u8) -> CameraRequest {
        CameraRequest::Start { mode }
    }

    #[test]
    fn pictures_come_one_after_the_other() {
        let mut test = Test::new(&[mode(48, 32, Jpeg)]);
        assert_eq!(test.asked(), [start(0)]);
        test.draw(&[]);
        assert!(!test.has_drawn(), "nothing covers the words of the program");
        test.picture(0, JPEG);
        assert_eq!(test.asked(), [CameraRequest::Next]);
        assert!(test.has_drawn());
        assert_eq!(test.memory[2] >> 16, 0xFE, "red");
        let last = test.memory.clone();
        test.memory.fill(NOTHING);
        test.picture(0, JPEG);
        assert_eq!(test.asked(), [], "the program still looks at the last one");
        assert!(test.memory.iter().all(|point| *point == NOTHING));
        test.viewer.take(ToView::Shown);
        test.draw(JPEG);
        assert_eq!(test.asked(), [CameraRequest::Next]);
        assert_eq!(test.memory, last);
    }

    #[test]
    fn a_new_size_shows_the_last_picture_again() {
        let mut test = Test::new(&[mode(48, 32, Jpeg)]);
        test.picture(0, JPEG);
        test.said();
        let (width, height) = (24, 16);
        test.viewer.take(ToView::Size { width, height });
        test.draw(&[]);
        let area = Area {
            x: 0,
            y: 0,
            width,
            height,
        };
        let drawn = FromView::Drawn {
            width,
            height,
            area,
        };
        assert_eq!(test.said(), [drawn]);
        let large = ToView::Size {
            width: u32::MAX,
            height: u32::MAX,
        };
        test.viewer.take(large);
        test.draw(&[]);
        assert!(!test.has_drawn(), "there is no room for it");
    }

    #[test]
    fn the_camera_is_off_while_nobody_sees_it() {
        let mut test = Test::new(&[mode(48, 32, Jpeg)]);
        test.picture(0, JPEG);
        test.asked();
        test.viewer.take(ToView::Shown);
        test.said();
        test.viewer.take(ToView::Visible(false));
        assert_eq!(test.asked(), [CameraRequest::Stop]);
        test.memory.fill(NOTHING);
        test.picture(0, JPEG);
        assert_eq!((test.asked(), test.said()), (vec![], vec![]));
        assert!(test.memory.iter().all(|point| *point == NOTHING));
        test.viewer.take(ToView::Visible(true));
        assert_eq!(test.asked(), [start(0)]);
        test.draw(&[]);
        assert!(test.has_drawn());
        assert!(test.memory.iter().all(|point| *point == GROUND));
    }

    #[test]
    fn it_stays_off_if_nobody_saw_the_view_yet() {
        let mut viewer = Viewer::default();
        let modes = vec![mode(48, 32, Jpeg)];
        viewer.camera(CameraEvent::Camera { modes });
        assert_eq!(viewer.next_request(), None);
    }

    #[test]
    fn the_next_mode_follows_one_that_fails() {
        use CameraProblem::{Crowded, Refused};
        let modes = [mode(48, 32, Yuy2), mode(640, 480, Yuy2), mode(48, 32, Jpeg)];
        let mut test = Test::new(&modes);
        assert_eq!(test.asked(), [start(1)]);
        test.fail(1, Crowded);
        assert_eq!(test.asked(), [start(0)]);
        test.fail(1, Refused);
        assert_eq!(test.asked(), [], "that was the last one");
        test.fail(0, Refused);
        assert_eq!(test.asked(), [start(2)]);
        assert_eq!(test.problem(), None);
        test.fail(2, Crowded);
        assert_eq!(test.asked(), []);
        assert_eq!(test.problem().as_deref(), Some(CROWDED));
        test.viewer.camera_is_gone();
        assert_eq!(test.problem(), None, "one reason is enough");
        test.viewer.take(ToView::Visible(false));
        test.viewer.take(ToView::Visible(true));
        assert_eq!(test.asked(), []);
    }

    #[test]
    fn a_camera_without_pictures_is_not_asked_forever() {
        let mut test = Test::new(&[mode(48, 32, Jpeg); 9]);
        for number in 0..MOST_SILENT {
            assert_eq!(test.asked(), [start(number)]);
            assert_eq!(test.problem(), None);
            test.fail(number, CameraProblem::Silent);
        }
        assert_eq!(test.asked(), []);
        assert_eq!(test.problem().as_deref(), Some(SILENT));
    }

    #[test]
    fn broken_pictures_are_never_shown() {
        let mut test = Test::new(&[mode(48, 32, Jpeg); 2]);
        assert_eq!(test.asked(), [start(0)]);
        for _ in 1..MOST_BROKEN {
            test.picture(0, &JPEG[..200]);
            assert_eq!(test.asked(), [CameraRequest::Next]);
        }
        assert!(!test.has_drawn());
        test.picture(0, &[]);
        assert_eq!(test.asked(), [CameraRequest::Stop, start(1)]);
    }

    #[test]
    fn it_says_why_there_is_no_picture() {
        for modes in [&[][..], &[mode(0, 0, Jpeg)], &[mode(7680, 4320, Jpeg)]] {
            let mut test = Test::new(modes);
            assert_eq!(test.asked(), []);
            assert_eq!(test.problem().as_deref(), Some(UNKNOWN));
        }
        let mut test = Test::new(&[mode(48, 32, Jpeg)]);
        test.picture(0, JPEG);
        test.viewer.camera_is_gone();
        assert_eq!(test.problem().as_deref(), Some(GONE));
        test.viewer.take(ToView::Shown);
        test.draw(&[]);
        assert!(test.memory.iter().all(|point| *point == GROUND));
    }

    #[test]
    fn the_program_always_gets_its_answers() {
        let mut viewer = Viewer::default();
        let key = Key {
            usage: 0x29,
            ..Key::default()
        };
        viewer.take(ToView::Key { key, letter: None });
        viewer.take(ToView::Read);
        viewer.take(ToView::Check(7));
        let all: Vec<_> = core::iter::from_fn(|| viewer.next_message()).collect();
        let expected = [
            FromView::Alive(7),
            FromView::Engine(ENGINE.into()),
            FromView::Unused(key),
            FromView::Text(FOR_THE_AI.into()),
            FromView::WasRead,
        ];
        assert_eq!(all, expected);
    }
}
