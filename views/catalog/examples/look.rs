//! Checks entries of the catalog, and draws the views in a usual and in a small
//! window. An entry is a file, or a folder with parts:
//!
//! `cargo run --example look -p evolos-catalog --target x86_64-pc-windows-gnu -- FOLDER ENTRY...`
//!
//! Ends with 2 if EvolOS cannot show one of them.

use std::{fs, path::Path, process::ExitCode};

use evolos_elements::{font::Fonts, paint::Picture};
use evolos_made::{Live, Made, Screen};
use evolos_views::{Ready, check};

#[path = "shared/files.rs"]
mod files;

const SIZES: [(&str, i32, i32); 2] = [("usual", 1366, 768), ("small", 800, 600)];
/// 24 December 2026, 15:04.
const NOW: f64 = 1_798_124_640.0;
const REFUSED: u8 = 2;

/// Without a view there is nothing to draw.
fn open(entry: &Path, name: &str) -> Result<Option<Screen>, String> {
    if !entry.is_dir() {
        let text = fs::read_to_string(entry).map_err(|error| error.to_string())?;
        let ready = Ready::read(name, &text)?;
        let view = check(&ready.description()).map_err(|refused| refused.model)?;
        return Ok(Some(Screen::new(Made::new(view, NOW, 1))));
    }
    let said = |problems: Vec<evolos_view_parts::Problem>| {
        let problems = problems.iter().map(ToString::to_string);
        problems.collect::<Vec<_>>().join("; ")
    };
    let (parts, has_view) = files::parts_in(entry)?;
    let checked = evolos_view_parts::check(&parts).map_err(said)?;
    if !has_view {
        return Ok(None);
    }
    Live::trial(&checked).map_err(said)?;
    Ok(Some(Screen::parts(Live::new(checked, NOW, 1))))
}

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let folder = arguments.next().expect("a folder for the pictures");
    let mut result = ExitCode::SUCCESS;
    for entry in arguments {
        let entry = Path::new(&entry);
        let name = entry.file_stem().expect("a name").to_string_lossy();
        let screen = match open(entry, &name) {
            Ok(screen) => screen,
            Err(problem) => {
                // GitHub would obey a line that begins with the right letters.
                println!("{name}: {}", problem.replace(['\r', '\n'], " "));
                result = ExitCode::from(REFUSED);
                continue;
            }
        };
        if let Some(mut screen) = screen {
            draw(&mut screen, Path::new(&folder), &name);
        }
        println!("{name}: fine");
    }
    result
}

fn draw(screen: &mut Screen, folder: &Path, name: &str) {
    for (size, width, height) in SIZES {
        let mut fonts = Fonts::new();
        let mut picture = Picture::new(width, height);
        let area = picture.whole();
        let items = screen.view(&mut fonts, area);
        picture.paint(&items, area, &mut fonts);
        let mut data = format!("P6 {width} {height} 255\n").into_bytes();
        for pixel in picture.pixels {
            data.extend_from_slice(&pixel.to_be_bytes()[1..]);
        }
        let target = folder.join(format!("{name}-{size}.ppm"));
        fs::write(target, data).expect("the picture");
    }
}
