//! Reads the text the boot loader writes, see `boot_info` there.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_cell::api::PAGE;
use evolos_protocol::{Computer, SavedFiles, Screen};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct BootInfo {
    pub computer: Computer,
    /// What the maker calls the PC and its mainboard.
    pub model: String,
    pub board: String,
    pub screen: Option<(u64, Screen)>,
    /// Files in the order of their handles.
    pub modules: Vec<String>,
    /// Files that could not be loaded, with the reason.
    pub missing: Vec<(String, String)>,
    pub saved_files: Option<SavedFiles>,
}

impl BootInfo {
    pub fn read(text: &str) -> BootInfo {
        let mut info = BootInfo::default();
        let computer = &mut info.computer;
        for (key, value) in text.lines().filter_map(|line| line.split_once(' ')) {
            match key {
                "version" => computer.version = value.to_string(),
                "cpu" => computer.processor = value.to_string(),
                "model" => info.model = value.to_string(),
                "board" => info.board = value.to_string(),
                "cores" => computer.cores = value.parse().unwrap_or(0),
                "memory" => {
                    computer.memory_mib = (value.parse::<u64>().unwrap_or(0) >> 20) as u32;
                }
                "firmware" => computer.firmware = value.to_string(),
                "secure-boot" => computer.secure_boot = value.to_string(),
                "screen" => {
                    info.screen = screen(value);
                    if let Some((_, screen)) = info.screen {
                        computer.screen = format!("{} x {}", screen.width, screen.height);
                    }
                }
                "module" => info.modules.push(value.to_string()),
                "missing" => {
                    let (name, reason) = value.split_once(' ').unwrap_or((value, ""));
                    info.missing.push((name.to_string(), reason.to_string()));
                }
                "saved" => info.saved_files = saved_files(value),
                _ => {}
            }
        }
        info
    }
}

fn screen(value: &str) -> Option<(u64, Screen)> {
    let parts: Vec<&str> = value.split(' ').collect();
    let &[address, width, height, stride, order] = parts.as_slice() else {
        return None;
    };
    let screen = Screen {
        width: width.parse().ok()?,
        height: height.parse().ok()?,
        stride: stride.parse().ok()?,
        blue_first: order == "bgr",
    };
    let plausible = screen.width > 0 && screen.height > 0 && screen.stride >= screen.width;
    plausible.then_some((address.parse().ok()?, screen))
}

fn saved_files(value: &str) -> Option<SavedFiles> {
    let (id, start) = value.split_once(' ')?;
    let id = u128::from_str_radix(id, 16)
        .ok()
        .filter(|_| id.len() == 32)?;
    Some(SavedFiles {
        id: id.to_be_bytes(),
        start: start.parse().ok()?,
    })
}

/// Whole pages the pixels of the screen lie in.
pub fn screen_bytes(screen: Screen) -> u64 {
    (u64::from(screen.stride) * u64::from(screen.height) * 4).next_multiple_of(PAGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_of_the_boot_loader_is_understood() {
        let info = BootInfo::read(
            "version 0.2.0\ncpu Some CPU @ 3 GHz\nmodel Maker Book 5\ncores 4\nmemory 8589934592\n\
             screen 3221225472 1920 1080 2048 bgr\nmodule CHAT.ELF\nmodule MODEL.ELF\n\
             missing MODEL.NRM does not fit\nfuture value\nodd",
        );
        assert_eq!(info.computer.processor, "Some CPU @ 3 GHz");
        assert_eq!((info.computer.cores, info.computer.memory_mib), (4, 8192));
        assert_eq!((&*info.model, &*info.board), ("Maker Book 5", ""));
        assert_eq!(info.computer.screen, "1920 x 1080");
        let (address, screen) = info.screen.unwrap();
        assert_eq!((address, screen.stride), (3221225472, 2048));
        assert!(screen.blue_first);
        assert_eq!(screen_bytes(screen), 2048 * 1080 * 4);
        assert_eq!(info.modules, ["CHAT.ELF", "MODEL.ELF"]);
        assert_eq!(
            info.missing,
            [("MODEL.NRM".to_string(), "does not fit".to_string())]
        );
    }

    #[test]
    fn the_place_of_the_saved_files_is_understood() {
        let read = |line: &str| BootInfo::read(line).saved_files;
        assert_eq!(
            read("saved 0102030405060708090a0b0c0d0e0f10 2048"),
            Some(SavedFiles {
                id: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
                start: 2048,
            })
        );
        for broken in [
            "",
            "saved 12 2048",
            "saved 0102030405060708090a0b0c0d0e0f10",
        ] {
            assert_eq!(read(broken), None);
        }
    }

    #[test]
    fn a_broken_screen_is_no_screen() {
        for line in ["", "1 2 3", "1 0 9 9 rgb", "1 9 9 8 rgb", "x 9 9 9 rgb"] {
            assert_eq!(BootInfo::read(&format!("screen {line}")).screen, None);
        }
    }
}
