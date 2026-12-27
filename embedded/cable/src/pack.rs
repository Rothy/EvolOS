//! Signs a firmware, to send it or to put it on the stick of EvolOS.

use std::{fs, path::Path};

use evolos_cable::firmware;
use evolos_device::{Offer, PublicKey, package};

use crate::known;

/// Signs a firmware with the key of this PC.
pub fn offer(content: &[u8]) -> Result<Offer, String> {
    let firmware = firmware(content)?;
    let publisher = known::publisher()?;
    let mark = publisher.sign(&firmware.signed_bytes());
    let mut signature = [[0; 32]; 2];
    signature[0].copy_from_slice(&mark[..32]);
    signature[1].copy_from_slice(&mark[32..]);
    Ok(Offer {
        firmware,
        publisher: PublicKey(publisher.public()),
        signature,
    })
}

/// Writes the signed file into this folder, under the name that EvolOS expects.
pub fn pack(file: &str, folder: &str) -> Result<String, String> {
    let content = fs::read(file).map_err(|error| format!("{file}: {error}"))?;
    let offer = offer(&content)?;
    let firmware = &offer.firmware;
    let name = package::file_name(&firmware.chip).ok_or("This chip has no name for a file.")?;
    let head = package::head(&offer).ok_or("The signature is too long.")?;
    let length = (head.len() + content.len()) as u32;
    if package::read_head(&head, length).is_none() {
        return Err("This firmware is too large.".into());
    }
    let path = Path::new(folder).join(name.as_str());
    let whole = [&head[..], &content].concat();
    fs::write(&path, whole).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(format!(
        "{}: firmware {} for {}, signed by {}",
        path.display(),
        firmware.version,
        firmware.chip,
        offer.publisher
    ))
}
