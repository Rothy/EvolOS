//! Keys and rights as a person writes them.

use evolos_device::{Owner, PublicKey, Publisher, Rights};

pub fn key(text: &str) -> Result<PublicKey, String> {
    let digits = text.as_bytes();
    let mut key = [0; 32];
    if digits.len() != 64 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return Err("A key has 64 digits from 0 to 9 and a to f.".into());
    }
    for (byte, pair) in key.iter_mut().zip(text.as_bytes().chunks(2)) {
        let digit = |at: usize| char::from(pair[at]).to_digit(16).unwrap_or(0) as u8;
        *byte = digit(0) << 4 | digit(1);
    }
    Ok(PublicKey(key))
}

pub fn rights(text: &str) -> Result<Rights, String> {
    let mut rights = Rights::default();
    for word in text.split(',') {
        match word {
            "observe" => rights.observe = true,
            "control" => rights.control = true,
            "develop" => rights.develop = true,
            _ => {
                return Err(format!(
                    "\"{word}\" is no right. Possible are observe, control and develop, with \
                     commas between them."
                ));
            }
        }
    }
    Ok(rights)
}

pub fn owners(key: Option<&PublicKey>, owners: &[Owner]) -> String {
    let mut text = match key {
        Some(key) => format!("Key of the device: {key}"),
        None => "The device has no key yet. Ask again in a moment.".into(),
    };
    if owners.is_empty() {
        text += "\nOwners: none, so it answers nobody over the network";
    }
    for owner in owners {
        let rights = owner.rights;
        let words = [
            (rights.observe, "observe"),
            (rights.control, "control"),
            (rights.develop, "develop"),
        ];
        let words: Vec<_> = words
            .iter()
            .filter(|(has, _)| *has)
            .map(|(_, word)| *word)
            .collect();
        let words = if words.is_empty() {
            "no rights".into()
        } else {
            words.join(",")
        };
        text += &format!("\nOwner \"{}\": {words}\n  {}", owner.name, owner.key);
    }
    text
}

pub fn publishers(publishers: &[Publisher]) -> String {
    if publishers.is_empty() {
        return "The device trusts nobody, so it takes no firmware over the network.".into();
    }
    let lines: Vec<_> = publishers
        .iter()
        .map(|publisher| format!("Publisher \"{}\"\n  {}", publisher.name, publisher.key))
        .collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_read_as_it_is_shown() {
        let shown = PublicKey(std::array::from_fn(|index| index as u8 * 8)).to_string();
        assert_eq!(key(&shown).unwrap().to_string(), shown);
        let long = format!("{shown}0");
        for wrong in [
            "",
            &shown[1..],
            &long,
            &shown.replace('0', "g"),
            &"ä".repeat(32),
        ] {
            assert!(key(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn rights_are_read_as_they_are_shown() {
        assert_eq!(rights("observe,control,develop"), Ok(Rights::ALL));
        for text in ["observe", "observe,develop"] {
            let owner = Owner {
                key: PublicKey([1; 32]),
                name: "PC".try_into().unwrap(),
                rights: rights(text).unwrap(),
            };
            assert!(owners(None, &[owner]).contains(&format!("\"PC\": {text}\n")));
        }
        for wrong in ["", "all", "observe, control"] {
            assert!(rights(wrong).is_err(), "{wrong}");
        }
    }
}
