//! Several EvolOS that manage a device together, in words for people.

use evolos_device::{Managers, Owner, Owners};

pub fn managers(managers: &Managers) -> String {
    if managers.all.is_empty() {
        return "No unit manages this device. Every owner may do what its rights say.".into();
    }
    let mut lines = vec![format!(
        "Number {}, change {}",
        managers.number, managers.counter
    )];
    lines.extend(managers.all.iter().map(|owner| {
        let leads = managers.leader == Some(owner.key);
        let task = if leads { "leads" } else { "may only read" };
        format!("\"{}\" {task}: {}", owner.name, owner.key)
    }));
    lines.join("\n")
}

/// The owners with these names or keys. The first one leads.
pub fn list(owners: &Owners, chosen: &[&str]) -> Result<Managers, String> {
    let find = |text: &&str| -> Result<Owner, String> {
        let fits = |owner: &&Owner| owner.name == **text || owner.key.to_string() == **text;
        let mut found = owners.iter().filter(fits);
        match (found.next(), found.next()) {
            (Some(owner), None) => Ok(owner.clone()),
            (None, _) => Err(format!("The device has no owner \"{text}\".")),
            _ => Err(format!(
                "The device has several owners \"{text}\". Use the key instead."
            )),
        }
    };
    let all: Owners = chosen.iter().map(find).collect::<Result<_, _>>()?;
    let leader = all.first().map(|owner| owner.key);
    Ok(Managers {
        leader,
        all,
        ..Managers::default()
    })
}

#[cfg(test)]
mod tests {
    use evolos_device::{PublicKey, Rights};

    use super::*;

    #[test]
    fn a_unit_is_chosen_by_name_or_key() {
        let owner = |name: &str, key| Owner {
            key: PublicKey([key; 32]),
            name: name.try_into().unwrap(),
            rights: Rights::ALL,
        };
        let owners = [owner("PC", 1), owner("PC", 2), owner("Flat", 3)];
        let owners: Owners = owners.into_iter().collect();
        let second = "02".repeat(32);
        let both = list(&owners, &["Flat", &second]).unwrap();
        assert_eq!(both.leader, Some(PublicKey([3; 32])));
        let text = managers(&both);
        assert!(text.contains("\"Flat\" leads: 0303"), "{text}");
        assert!(text.contains("\"PC\" may only read: 0202"), "{text}");
        assert!(list(&owners, &["PC"]).unwrap_err().contains("several"));
        assert!(list(&owners, &["House"]).is_err());
        assert_eq!(list(&owners, &[]).unwrap(), Managers::default());
    }
}
