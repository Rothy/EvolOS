//! Finds the mistakes in shared drivers without running them:
//!
//! `cargo run --example check -p evolos-driver --target x86_64-pc-windows-gnu -- FOLDER...`
//!
//! Ends with 2 if EvolOS cannot run one of them.

use evolos_protocol::Bus;
use std::{fs, path::Path, process::ExitCode};

const REFUSED: u8 = 2;

fn check(folder: &Path) -> Result<(), String> {
    let read = |name| fs::read_to_string(folder.join(name)).map_err(|error| error.to_string());
    let has = |line| Ok::<_, String>(read("driver.toml")?.lines().any(|one| one == line));
    let bus = if has("bus = \"pci\"")? {
        Bus::Pci
    } else {
        Bus::Usb
    };
    evolos_driver::check_for(bus, &read("program.js")?)
}

fn main() -> ExitCode {
    let mut result = ExitCode::SUCCESS;
    for folder in std::env::args().skip(1) {
        let folder = Path::new(&folder);
        let name = folder.file_name().expect("a name").to_string_lossy();
        match check(folder) {
            Ok(()) => println!("{name}: fine"),
            Err(problem) => {
                // GitHub would obey a line that begins with the right letters.
                println!("{name}: {}", problem.replace(['\r', '\n'], " "));
                result = ExitCode::from(REFUSED);
            }
        }
    }
    result
}
