//! What this PC keeps in the folder of the user: its private key and the
//! devices that it is paired with.

use std::{
    collections::BTreeMap,
    fs, io,
    net::IpAddr,
    path::{Path, PathBuf},
};

use evolos_cable::key;
use evolos_device::PublicKey;
use evolos_secure::{Identity, Key, Publisher};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
struct Devices(BTreeMap<String, Entry>);

#[derive(Serialize, Deserialize)]
struct Entry {
    key: String,
    addresses: Vec<IpAddr>,
}

pub struct Device {
    pub key: PublicKey,
    pub addresses: Vec<IpAddr>,
}

/// Makes the key of this PC if there is none.
pub fn identity() -> Result<Identity, String> {
    kept_key("private-key").map(Identity::from_private)
}

/// Signs the firmware that this PC sends. The key is another one, because it
/// has another task.
pub fn publisher() -> Result<Publisher, String> {
    kept_key("publisher-key").map(Publisher::from_private)
}

fn kept_key(name: &str) -> Result<Key, String> {
    let path = folder()?.join(name);
    if let Some(text) = read(&path)? {
        let private = key(text.trim()).map_err(|_| format!("{}: damaged", path.display()))?;
        return Ok(private.0);
    }
    let mut private = [0; 32];
    if !random(&mut private) {
        return Err("This PC has no secure random numbers.".into());
    }
    write(&path, &PublicKey(private).to_string())?;
    Ok(private)
}

pub fn device(name: &str) -> Result<Device, String> {
    let (_, Devices(devices)) = devices()?;
    let Some(entry) = devices.get(name) else {
        let names: Vec<_> = devices.into_keys().collect();
        return Err(format!(
            "This PC is not paired with \"{name}\". It knows: {}.",
            if names.is_empty() {
                "nothing".into()
            } else {
                names.join(", ")
            }
        ));
    };
    Ok(Device {
        key: key(&entry.key)?,
        addresses: entry.addresses.clone(),
    })
}

/// Replaces an entry with the same name, and one with the same key.
pub fn keep(name: &str, device: &Device) -> Result<(), String> {
    let (path, Devices(mut devices)) = devices()?;
    let key = device.key.to_string();
    devices.retain(|_, entry| entry.key != key);
    let addresses = device.addresses.clone();
    devices.insert(name.into(), Entry { key, addresses });
    let text = toml::to_string(&Devices(devices)).map_err(|error| error.to_string())?;
    write(&path, &text)
}

fn devices() -> Result<(PathBuf, Devices), String> {
    let path = folder()?.join("devices.toml");
    let devices = match read(&path)? {
        Some(text) => {
            toml::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?
        }
        None => Devices::default(),
    };
    Ok((path, devices))
}

fn folder() -> Result<PathBuf, String> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"))
    };
    let folder = base
        .ok_or("The folder of the user is unknown.")?
        .join("evolos-cable");
    fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    Ok(folder)
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // On Windows, the folder already belongs to the user alone.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(path)
        .and_then(|mut file| io::Write::write_all(&mut file, text.as_bytes()))
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(windows)]
pub fn random(bytes: &mut [u8]) -> bool {
    use std::ffi::c_void;

    const SYSTEM: u32 = 2;

    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(method: *mut c_void, data: *mut u8, length: u32, flags: u32) -> i32;
    }

    let Ok(length) = bytes.len().try_into() else {
        return false;
    };
    // SAFETY: The system writes only as many bytes as there are.
    unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), length, SYSTEM) == 0 }
}

#[cfg(not(windows))]
pub fn random(bytes: &mut [u8]) -> bool {
    fs::File::open("/dev/urandom")
        .and_then(|mut file| io::Read::read_exact(&mut file, bytes))
        .is_ok()
}
