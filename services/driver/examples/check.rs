//! Finds the mistakes in drivers of USB devices without running them:
//!
//! `cargo run --example check -p evolos-driver --target x86_64-pc-windows-gnu -- FOLDER...`
//!
//! Ends with 2 if EvolOS cannot run one of them.

use std::{fs, path::Path, process::ExitCode};

const REFUSED: u8 = 2;

fn main() -> ExitCode {
    let mut result = ExitCode::SUCCESS;
    for folder in std::env::args().skip(1) {
        let folder = Path::new(&folder);
        let name = folder.file_name().expect("a name").to_string_lossy();
        let program = fs::read_to_string(folder.join("program.js"));
        let checked = program.map_err(|error| error.to_string());
        match checked.and_then(|program| evolos_driver::check_usb(&program)) {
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
