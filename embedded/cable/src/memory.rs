//! Saves everything a chip has in its memory, and replaces it.

use std::{fs::File, io::Write, path::Path, time::Instant};

use evolos_cable::looked;
use evolos_recognize::{Answer, Event, Order, PIECE};

use crate::port::Stay;

/// Saves the memory to a file that does not exist yet.
pub fn save(port: &str, file: &str) -> Result<String, String> {
    let (stay, size) = begin(port)?;
    let mut stay = Leaving(stay);
    save_to(&mut stay.0, size, file)?;
    Ok(format!("Saved {} KB to {file}.", size >> 10))
}

/// Saves the memory to `old`, and only then replaces all of it with `new`. What
/// is behind the end of `new` gets empty.
pub fn replace(port: &str, new: &str, old: &str) -> Result<String, String> {
    let data = std::fs::read(new).map_err(|error| format!("{new}: {error}"))?;
    let (stay, size) = begin(port)?;
    let mut stay = Leaving(stay);
    if data.len() > size {
        return Err(format!("{new} is larger than the memory of the chip."));
    }
    save_to(&mut stay.0, size, old)?;
    each(size, "Replaced", |start| {
        let piece = data.iter().skip(start).take(PIECE).copied().collect();
        let why = match stay.0.order(Order::Write(start as u32, piece)) {
            Ok(Event::Written) => return Ok(()),
            Ok(_) => String::from("the chip did not take it"),
            Err(error) => error,
        };
        Err(format!(
            "It stopped at {start:#x}: {why}. The board does not work now. What it had before is \
             in {old}. Connect it again and put that back."
        ))
    })?;
    Ok(format!(
        "The chip has {new} now. Before that, it had {old}."
    ))
}

/// The chip starts normally again, whatever happens.
struct Leaving(Stay);

impl Drop for Leaving {
    fn drop(&mut self) {
        // Nothing can be done if the cable is gone.
        let _ = self.0.order(Order::Leave);
    }
}

fn begin(port: &str) -> Result<(Stay, usize), String> {
    match Stay::begin(port)? {
        (stay, Event::Arrived(details)) if details.is_open() => {
            println!("{}", looked(&Answer::Chip(details.clone())));
            Ok((stay, details.memory.unwrap_or(0) as usize))
        }
        (stay, Event::Arrived(details)) => {
            drop(Leaving(stay));
            Err(looked(&Answer::Chip(details)))
        }
        _ => Err(looked(&Answer::Silent)),
    }
}

fn save_to(stay: &mut Stay, size: usize, name: &str) -> Result<(), String> {
    let wrong = |error: std::io::Error| format!("{name}: {error}");
    let mut file = File::create_new(name).map_err(wrong)?;
    let mut all = Vec::new();
    let saved = each(size, "Saved", |start| {
        match stay.order(Order::Read(start as u32))? {
            Event::Read(piece) => {
                file.write_all(&piece).map_err(wrong)?;
                all.extend(piece);
                Ok(())
            }
            _ => Err(format!("The chip did not give the piece at {start:#x}.")),
        }
    });
    let saved = saved.and_then(|()| file.sync_all().map_err(wrong));
    drop(file);
    let saved = saved.and_then(|()| match std::fs::read(name).map_err(wrong)? == all {
        true => Ok(()),
        false => Err(format!("{name} is not what was written to it.")),
    });
    if saved.is_err() {
        // Half of a memory must not look like a whole one.
        let _ = std::fs::remove_file(Path::new(name));
    }
    saved
}

fn each(
    size: usize,
    what: &str,
    mut step: impl FnMut(usize) -> Result<(), String>,
) -> Result<(), String> {
    let begin = Instant::now();
    let mut shown = 0;
    for start in (0..size).step_by(PIECE) {
        step(start)?;
        let percent = (start + PIECE) * 100 / size;
        if percent / 25 > shown {
            shown = percent / 25;
            println!("{what} {percent} % in {} s", begin.elapsed().as_secs());
        }
    }
    Ok(())
}
