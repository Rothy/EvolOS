//! Reads the text the boot loader writes, see `boot_info` there.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::fmt;
use evolos_cell::api::PAGE;
use evolos_protocol::{Computer, RunningModel, SavedFiles, Screen, StartProblem, is_offer_id};
use evolos_random::Seeds;
use evolos_release::{Place, read_options};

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
    pub running_model: RunningModel,
    /// When the PC started, in seconds since 1970.
    pub date: Option<u64>,
    /// `None` if there is no room for updates.
    pub version: Option<VersionPlace>,
    /// The number and the name of the version whose trial failed.
    pub failed: Option<(u32, String)>,
    pub random: FirmwareRandom,
    /// Devices reach only the memory of their drivers.
    pub limits_devices: bool,
    /// Why they reach all memory.
    pub no_limit: String,
}

/// What the firmware answered when it was asked for random numbers. Empty if it
/// was not asked or has none.
#[derive(Default, PartialEq, Eq)]
pub struct FirmwareRandom(Vec<u8>);

impl FirmwareRandom {
    fn read(text: &str) -> FirmwareRandom {
        let parts = text.as_bytes().chunks(32);
        let parts = parts.map(|part| random_number(str::from_utf8(part).ok()?));
        let parts: Option<Vec<[u8; 16]>> = parts.collect();
        FirmwareRandom(parts.unwrap_or_default().concat())
    }

    /// `extra` does not count as secure.
    pub fn seeds(&self, extra: u64) -> Option<Seeds> {
        Seeds::new(&self.0, extra)
    }
}

/// Says nothing about the numbers, wherever this is printed.
impl fmt::Debug for FirmwareRandom {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}

/// Which version runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionPlace {
    /// The number of the copied version.
    pub base: [u8; 16],
    pub place: Place,
    pub is_trial: bool,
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
                "date" => info.date = seconds(value),
                "random" => info.random = FirmwareRandom::read(value),
                "saved" => info.saved_files = saved_files(value),
                "running" if is_offer_id(value) => info.running_model.id = Some(value.to_string()),
                "refused" => info.running_model.problem = start_problem(value),
                "included" => included(value, &mut info.running_model),
                "place" => info.version = version_place(value),
                "devices" => match value.split_once(' ') {
                    Some(("free", reason)) => info.no_limit = reason.into(),
                    _ => info.limits_devices = value == "limited",
                },
                "failed" => {
                    info.failed = value
                        .split_once(' ')
                        .and_then(|(number, name)| Some((number.parse().ok()?, name.into())));
                }
                _ => {}
            }
        }
        if info.screen.is_none() {
            info.computer.screen = "none, drawing into memory".into();
        }
        info
    }

    /// What devices reach, for the hardware report.
    pub fn devices(&self) -> String {
        if self.limits_devices {
            "reach only the memory of their drivers".into()
        } else if self.no_limit.is_empty() {
            "can reach all memory".into()
        } else {
            format!("can reach all memory: {}", self.no_limit)
        }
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
    let mut words = value.split(' ');
    Some(SavedFiles {
        id: random_number(words.next()?)?,
        start: words.next()?.parse().ok()?,
        partition: words.next().and_then(random_number),
    })
}

fn random_number(text: &str) -> Option<[u8; 16]> {
    let number = u128::from_str_radix(text, 16).ok();
    let number = number.filter(|_| text.len() == 32)?;
    Some(number.to_be_bytes())
}

fn version_place(value: &str) -> Option<VersionPlace> {
    let (base, options) = value.split_once(' ')?;
    let (place, is_trial) = read_options(options);
    Some(VersionPlace {
        base: random_number(base)?,
        place,
        is_trial,
    })
}

fn start_problem(value: &str) -> Option<(String, StartProblem)> {
    let (reason, id) = value.split_once(' ')?;
    let problem = reason_of(reason)?;
    is_offer_id(id).then(|| (id.to_string(), problem))
}

fn reason_of(word: &str) -> Option<StartProblem> {
    match word {
        "missing" => Some(StartProblem::Missing),
        "memory" => Some(StartProblem::Memory),
        "unreadable" => Some(StartProblem::Unreadable),
        _ => None,
    }
}

/// The model that came with EvolOS has no id here.
fn included(state: &str, model: &mut RunningModel) {
    model.has_included = true;
    if state == "runs" {
        model.id = Some(String::new());
    } else if let Some(problem) = reason_of(state) {
        // What hinders the chosen one is more important.
        model.problem.get_or_insert((String::new(), problem));
    }
}

/// Seconds from the start of 1970 to a date and a time.
fn seconds(value: &str) -> Option<u64> {
    const BEFORE_1970: u64 = 719_468;
    let parts: Option<Vec<u64>> = value.split(' ').map(|part| part.parse().ok()).collect();
    let &[year, month, day, hour, minute, second] = parts?.as_slice() else {
        return None;
    };
    let is_date = (1970..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second < 60;
    if !is_date {
        return None;
    }
    // Counts from March, so that the leap day is the last of a year.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day - 1;
    Some((((days - BEFORE_1970) * 24 + hour) * 60 + minute) * 60 + second)
}

/// What the display draws into if the firmware offers no picture. Nobody sees it,
/// but everything else works as on any other PC.
pub const SCREEN_IN_MEMORY: Screen = Screen {
    width: 1920,
    height: 1080,
    stride: 1920,
    blue_first: true,
};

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
             missing MODEL.GGU does not fit\nfuture value\nodd",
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
            [("MODEL.GGU".to_string(), "does not fit".to_string())]
        );
    }

    #[test]
    fn the_place_of_the_saved_files_is_understood() {
        let read = |line: &str| BootInfo::read(line).saved_files;
        let expected = |partition| {
            Some(SavedFiles {
                id: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
                start: 2048,
                partition,
            })
        };
        let line = "saved 0102030405060708090a0b0c0d0e0f10 2048";
        assert_eq!(read(line), expected(None));
        let with_partition = format!("{line} 000000000000000000000000000000ff");
        let mut partition = [0; 16];
        partition[15] = 0xFF;
        assert_eq!(read(&with_partition), expected(Some(partition)));
        assert_eq!(read(&format!("{line} ff")), expected(None));
        for broken in [
            "",
            "saved 12 2048",
            "saved 0102030405060708090a0b0c0d0e0f10",
        ] {
            assert_eq!(read(broken), None);
        }
    }

    #[test]
    fn the_running_version_is_understood() {
        let base = [1; 16];
        let hex = "01".repeat(16);
        for (options, place, is_trial) in [
            ("copied", Place::Copied, false),
            ("a trial", Place::A, true),
            ("b", Place::B, false),
        ] {
            let info = BootInfo::read(&format!("place {hex} {options}"));
            let version = VersionPlace {
                base,
                place,
                is_trial,
            };
            assert_eq!(info.version, Some(version));
        }
        for broken in ["", "place", "place 12 a", "place a"] {
            assert_eq!(BootInfo::read(broken).version, None);
        }
        let failed = BootInfo::read("failed 7 0.4.0").failed;
        assert_eq!(failed, Some((7, "0.4.0".to_string())));
        assert_eq!(BootInfo::read("failed x 0.4.0").failed, None);
    }

    #[test]
    fn what_devices_reach_is_understood() {
        for (line, limits, devices) in [
            (
                "devices limited",
                true,
                "reach only the memory of their drivers",
            ),
            (
                "devices free this PC has no VT-d",
                false,
                "can reach all memory: this PC has no VT-d",
            ),
            ("", false, "can reach all memory"),
            ("devices unknown", false, "can reach all memory"),
        ] {
            let info = BootInfo::read(line);
            assert_eq!((info.limits_devices, &*info.devices()), (limits, devices));
        }
    }

    #[test]
    fn the_running_model_is_understood() {
        let read = |line: &str| BootInfo::read(line).running_model;
        assert_eq!(
            read("running a-1.5"),
            RunningModel {
                id: Some("a-1.5".into()),
                problem: None,
                has_included: false,
            }
        );
        for (reason, problem) in [
            ("missing", StartProblem::Missing),
            ("memory", StartProblem::Memory),
            ("unreadable", StartProblem::Unreadable),
        ] {
            assert_eq!(
                read(&format!("refused {reason} a-1.5")),
                RunningModel {
                    id: None,
                    problem: Some(("a-1.5".into(), problem)),
                    has_included: false,
                }
            );
        }
        let both = read("refused memory a-1.5\nincluded runs");
        assert_eq!((both.id.as_deref(), both.has_included), (Some(""), true));
        assert_eq!(both.problem, Some(("a-1.5".into(), StartProblem::Memory)));
        let waits = read("running a-1.5\nincluded waits");
        assert_eq!((&*waits.id.unwrap(), waits.has_included), ("a-1.5", true));
        let fails = read("included memory");
        assert_eq!((fails.id, fails.has_included), (None, true));
        assert_eq!(fails.problem, Some(("".into(), StartProblem::Memory)));
        let both = read("refused missing a-1.5\nincluded unreadable");
        assert_eq!(both.problem, Some(("a-1.5".into(), StartProblem::Missing)));
        for broken in [
            "",
            "running",
            "running a b",
            "running ../a",
            "refused memory",
            "refused memory ",
            "refused memory a b",
            "refused other a",
        ] {
            assert_eq!(read(broken), RunningModel::default(), "{broken}");
        }
    }

    #[test]
    fn the_random_numbers_of_the_firmware_are_understood() {
        let bytes: Vec<u8> = (0..128).collect();
        let text: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        let info = BootInfo::read(&format!("random {text}"));
        assert_eq!(info.random, FirmwareRandom(bytes));
        assert!(info.random.seeds(0).is_some());
        assert_eq!(format!("{:?}", info.random), "128 bytes");
        for broken in [
            "",
            "random ",
            "random 00",
            &format!("random {text}0"),
            "random \u{e4}",
        ] {
            let random = BootInfo::read(broken).random;
            assert!(random.seeds(0).is_none(), "{broken}");
        }
    }

    #[test]
    fn the_date_is_understood() {
        for (date, expected) in [
            ("1970 1 1 0 0 0", Some(0)),
            ("2000 2 29 12 0 0", Some(951_825_600)),
            ("2000 3 1 0 0 0", Some(951_868_800)),
            ("2026 12 24 18 30 15", Some(1_798_137_015)),
            ("2100 3 1 0 0 0", Some(4_107_542_400)),
            ("1969 12 31 0 0 0", None),
            ("2026 0 1 0 0 0", None),
            ("2026 13 1 0 0 0", None),
            ("2026 1 0 0 0 0", None),
            ("2026 1 1 24 0 0", None),
            ("2026 1 1 0 0 -1", None),
            ("2026 1 1", None),
            ("99999999999999999999 1 1 0 0 0", None),
            ("", None),
        ] {
            let info = BootInfo::read(&format!("date {date}"));
            assert_eq!(info.date, expected, "{date}");
        }
    }

    /// The cell of the display may use 64 MiB, for this and for the window.
    #[test]
    fn a_screen_in_memory_is_as_large_as_others() {
        let screen = SCREEN_IN_MEMORY;
        let line = format!(
            "screen 4096 {} {} {} bgr",
            screen.width, screen.height, screen.stride
        );
        assert_eq!(BootInfo::read(&line).screen, Some((4096, screen)));
        assert!(2 * screen_bytes(screen) < 32 << 20);
    }

    #[test]
    fn a_broken_screen_is_no_screen() {
        for line in ["", "1 2 3", "1 0 9 9 rgb", "1 9 9 8 rgb", "x 9 9 9 rgb"] {
            let info = BootInfo::read(&format!("screen {line}"));
            assert_eq!(info.screen, None);
            assert_eq!(info.computer.screen, "none, drawing into memory");
        }
    }
}
