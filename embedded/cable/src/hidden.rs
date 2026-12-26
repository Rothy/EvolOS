//! Reads a password without showing it.

use std::io::{IsTerminal, Write, stderr, stdin};

pub fn ask(question: &str) -> Result<String, String> {
    eprint!("{question}");
    stderr().flush().map_err(|error| error.to_string())?;
    let mut line = String::new();
    let typed = stdin().is_terminal();
    let result = {
        let _hidden = typed.then(Hidden::new).transpose()?;
        stdin().read_line(&mut line)
    };
    if typed {
        eprintln!();
    }
    result.map_err(|error| error.to_string())?;
    Ok(line.trim_end_matches(['\r', '\n']).into())
}

/// The terminal shows nothing that is typed until this is dropped.
struct Hidden(#[cfg(windows)] u32);

const FAILED: &str = "This terminal cannot hide a password.";

#[cfg(windows)]
mod console {
    use std::{ffi::c_void, os::windows::io::AsRawHandle};

    const ECHO: u32 = 4;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleMode(console: *mut c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(console: *mut c_void, mode: u32) -> i32;
    }

    pub fn set(mode: u32) -> bool {
        // SAFETY: The handle of the standard input stays valid.
        unsafe { SetConsoleMode(std::io::stdin().as_raw_handle().cast(), mode) != 0 }
    }

    pub fn hide() -> Option<u32> {
        let mut mode = 0;
        // SAFETY: As above, and `mode` is there to be written.
        let known =
            unsafe { GetConsoleMode(std::io::stdin().as_raw_handle().cast(), &raw mut mode) != 0 };
        (known && set(mode & !ECHO)).then_some(mode)
    }
}

#[cfg(windows)]
impl Hidden {
    fn new() -> Result<Self, String> {
        console::hide().map(Self).ok_or_else(|| FAILED.into())
    }
}

#[cfg(windows)]
impl Drop for Hidden {
    fn drop(&mut self) {
        console::set(self.0);
    }
}

#[cfg(not(windows))]
fn stty(option: &str) -> bool {
    std::process::Command::new("stty")
        .arg(option)
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(not(windows))]
impl Hidden {
    fn new() -> Result<Self, String> {
        if stty("-echo") {
            Ok(Self())
        } else {
            Err(FAILED.into())
        }
    }
}

#[cfg(not(windows))]
impl Drop for Hidden {
    fn drop(&mut self) {
        stty("echo");
    }
}
