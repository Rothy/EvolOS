//! Shows the key of an EvolOS and adds a device to its list, in the file on its
//! stick. `tools/pair.py` uses it while EvolOS cannot pair by itself.
//!
//! ```text
//! pair FILE                         show the key
//! pair FILE publisher               show the key that signs firmware
//! pair FILE NAME KEY ADDRESS...     add a device
//! ```

use std::{
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    process::ExitCode,
};

use evolos_cable::key;
use evolos_device::PublicKey;
use evolos_devices::{Change, ListFile, NotAdded};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match arguments[..] {
        [file] => own_key(file, ListFile::own_key),
        [file, "publisher"] => own_key(file, ListFile::publisher),
        [file, name, device, ref addresses @ ..] if !addresses.is_empty() => {
            add(file, name, device, addresses)
        }
        _ => Err("Usage: pair FILE [NAME KEY ADDRESS...]".into()),
    };
    match result {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn read(file: &str) -> Result<ListFile, String> {
    let data = fs::read(file).map_err(|error| format!("{file}: {error}"))?;
    let list = ListFile::read(&data);
    list.ok_or("This is no list of devices, or one of another version of EvolOS.".into())
}

fn own_key(file: &str, which: fn(&ListFile) -> Option<PublicKey>) -> Result<String, String> {
    let key = which(&read(file)?);
    let key = key.ok_or("This EvolOS has no key yet. Start it once and turn it off.")?;
    Ok(key.to_string())
}

fn add(file: &str, name: &str, device: &str, addresses: &[&str]) -> Result<String, String> {
    let list = read(file)?;
    let device = key(device)?;
    if let Some((_, known)) = list.names().iter().find(|(key, _)| *key == device) {
        return Ok(format!(
            "The device is in the list already, as \"{known}\"."
        ));
    }
    let addresses: Result<Vec<_>, _> = addresses.iter().map(|text| text.parse()).collect();
    let addresses = addresses.map_err(|_| "An address looks like 192.168.1.40:48630.")?;
    let change = list
        .add(device, name, &addresses)
        .map_err(|problem| match problem {
            NotAdded::Name => "Another device has this name, or it is too long.",
            NotAdded::Full | NotAdded::Known => "There is no room for this device.",
        })?;
    write(file, &change).map_err(|error| format!("{file}: {error}"))?;
    Ok(format!("Added \"{name}\"."))
}

fn write(file: &str, change: &Change) -> std::io::Result<()> {
    let mut file = File::options().write(true).open(file)?;
    file.seek(SeekFrom::Start(change.start as u64))?;
    file.write_all(&change.data)?;
    file.sync_all()
}
