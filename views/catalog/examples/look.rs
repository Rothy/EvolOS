//! Draws entries of the catalog, in a usual and in a small window:
//!
//! `cargo run --example look -p evolos-catalog --target x86_64-pc-windows-gnu -- FOLDER FILE...`

use std::{fs, path::Path};

use evolos_elements::{font::Fonts, paint::Picture};
use evolos_made::{Made, Screen};
use evolos_views::{Ready, check};

const SIZES: [(&str, i32, i32); 2] = [("usual", 1366, 768), ("small", 800, 600)];

fn main() {
    let mut arguments = std::env::args().skip(1);
    let folder = arguments.next().expect("a folder for the pictures");
    for file in arguments {
        let name = Path::new(&file).file_stem().expect("a file");
        let name = name.to_string_lossy();
        let text = fs::read_to_string(&file).expect("the file");
        let ready = match Ready::read(&name, &text) {
            Ok(ready) => ready,
            Err(problem) => {
                // GitHub would obey a line that begins with the right letters.
                let problem = problem.to_string().replace(['\r', '\n'], " ");
                println!("{name}: {problem}");
                continue;
            }
        };
        let view = check(&ready.description()).expect("it was just checked");
        // 24 December 2026, 15:04.
        let mut screen = Screen::new(Made::new(view, 1_798_124_640.0, 1));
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
            let target = Path::new(&folder).join(format!("{name}-{size}.ppm"));
            fs::write(target, data).expect("the picture");
        }
        println!("{name}: fine");
    }
}
