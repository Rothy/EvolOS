use super::*;
use crate::{
    entries::{self, Joins, Network},
    kdbx::tests::{FILES, Lender, PASSPHRASE, random},
};
use alloc::{format, string::String, vec};

const DATE: Option<u64> = Some(1_798_502_400);

fn derived(file: &[u8]) -> Derived {
    let locked = Locked::read(file).unwrap();
    let derived = locked.derive(PASSPHRASE, &mut Lender::new(1 << 16));
    derived.unwrap()
}

fn document(file: &[u8], derived: &Derived) -> String {
    let locked = Locked::read(file).unwrap();
    let data = locked.content(derived).ok().unwrap();
    let book = Content::read(&data).unwrap().book().unwrap();
    let pieces = edit::unchanged(&book).unwrap();
    String::from_utf8(joined(&pieces, None).to_vec()).unwrap()
}

fn network(joins: Joins, name: &str, password: &str) -> Network {
    Network {
        joins,
        name: name.into(),
        password: Zeroizing::new(password.into()),
    }
}

/// For the PC.
fn with_network(
    file: &[u8],
    derived: &Derived,
    (name, password): (&str, &str),
    random: Random,
    date: Option<u64>,
) -> Result<Vec<u8>, KeepProblem> {
    let network = network(Joins::Pc, name, password);
    super::with_network(file, derived, &network, random, date)
}

fn has(file: &[u8], derived: &Derived, name: &str, password: &str) -> bool {
    let entries = Locked::read(file).unwrap().open(derived).ok().unwrap();
    entries::has(&entries, &network(Joins::Pc, name, password))
}

#[test]
fn a_network_is_added_and_everything_else_stays() {
    for file in FILES {
        let derived = derived(file);
        let new = with_network(file, &derived, ("Café & <1>", "pa ss<&>ä"), random, DATE);
        let new = new.unwrap();
        assert!(has(&new, &derived, "Café & <1>", "pa ss<&>ä"));
        let (before, after) = (document(file, &derived), document(&new, &derived));
        let start = before.bytes().zip(after.bytes());
        let start = start.take_while(|(one, other)| one == other).count();
        let rest = before.len() - start;
        let entry = &after[start..after.len() - rest];
        assert!(after.ends_with(&before[start..]), "nothing is gone");
        assert!(entry.contains("Caf\u{e9} &amp; &lt;1&gt;"), "{entry}");
        assert_eq!(entry.matches("wifi:").count(), 1);
    }
}

#[test]
fn another_password_replaces_the_old_one_and_keeps_it_in_the_history() {
    for file in FILES {
        let derived = derived(file);
        let mut file = file.to_vec();
        for password in ["first", "second", "third"] {
            file = with_network(&file, &derived, ("Home", password), random, DATE).unwrap();
            assert!(has(&file, &derived, "Home", password));
        }
        let all = document(&file, &derived);
        let place = |text| all.find(text).unwrap();
        assert!(place("third") < place("first") && place("first") < place("second"));
        let entries = Locked::read(&file).unwrap().open(&derived).ok().unwrap();
        assert_eq!(entries::networks(&entries, Joins::Pc).len(), 1);
    }
}

#[test]
fn an_entry_for_devices_and_one_for_the_pc_do_not_touch_each_other() {
    let file = include_bytes!("../../../../../tests/keys/with-wifi.kdbx");
    let derived = derived(file);
    let found = |file: &[u8]| {
        let entries = Locked::read(file).unwrap().open(&derived).ok().unwrap();
        [Joins::Pc, Joins::Devices].map(|joins| {
            let networks = entries::networks(&entries, joins).into_iter();
            let networks = networks.map(|it| [it.name.as_str(), it.password.as_str()].join(": "));
            networks.collect::<Vec<_>>()
        })
    };
    let pc = "Home: password of the PC";
    let garage = "Garage: password of the garage";
    let before = found(file);
    assert_eq!(before[0], [pc]);
    assert_eq!(before[1], ["Home: password for devices", garage]);

    let save = |file: &[u8], joins, password| {
        let network = network(joins, "Home", password);
        super::with_network(file, &derived, &network, random, DATE).unwrap()
    };
    let new = save(file, Joins::Devices, "another one");
    assert_eq!(found(&new)[0], [pc]);
    assert_eq!(found(&new)[1], ["Home: another one", garage]);
    let text = document(&new, &derived);
    let place = |text: &str, wanted| text.find(wanted).unwrap();
    let history = &text[place(&text, "another one")..];
    let history = &history[place(history, "<History>")..place(history, "</History>")];
    assert!(
        history.contains("password for devices"),
        "the old one stays"
    );

    let new = save(&new, Joins::Pc, "a newer one");
    assert_eq!(found(&new)[0], ["Home: a newer one"]);
    assert_eq!(found(&new)[1], ["Home: another one", garage]);
}

#[test]
fn nothing_random_is_used_twice() {
    for file in FILES {
        let derived = derived(file);
        let save = || with_network(file, &derived, ("Home", "secret"), random, DATE).unwrap();
        let files = [file.to_vec(), save(), save()];
        let locked = files.each_ref().map(|file| Locked::read(file).unwrap());
        let keys = locked.each_ref().map(|locked| locked.key(&derived));
        let starts = locked.each_ref().map(|locked| match &locked.cipher {
            Cipher::Aes(start) => start.to_vec(),
            Cipher::ChaCha20(nonce) => nonce.to_vec(),
        });
        let inner = locked.each_ref().map(|locked| {
            let data = locked.content(&derived).ok().unwrap();
            let mut fields = Reader(Content::read(&data).unwrap().fields);
            let mut fields = core::iter::from_fn(|| fields.field());
            let key = fields.find(|(kind, _)| *kind == CONTENT_KEY).unwrap();
            key.1.to_vec()
        });
        for (one, other) in [(0, 1), (0, 2), (1, 2)] {
            assert_ne!(keys[one], keys[other]);
            assert_ne!(starts[one], starts[other]);
            assert_ne!(inner[one], inner[other]);
        }
    }
}

#[test]
fn without_random_numbers_nothing_is_written() {
    let derived = derived(FILES[0]);
    for good in 0..4 {
        use core::sync::atomic::{AtomicU32, Ordering};
        static LEFT: AtomicU32 = AtomicU32::new(0);
        LEFT.store(good, Ordering::Relaxed);
        let short = |bytes: &mut [u8]| {
            let left = LEFT.try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                left.checked_sub(1)
            });
            left.is_ok() && random(bytes)
        };
        let new = with_network(FILES[0], &derived, ("Home", "secret"), short, DATE);
        assert_eq!(new.err(), Some(KeepProblem::Random), "{good}");
        assert!(new_file(PASSPHRASE, &mut Lender::new(1 << 16), |_| false).is_err());
    }
}

#[test]
fn a_new_file_opens_with_its_passphrase_only() {
    let mut memory = Lender::new(1 << 16);
    let (file, derived) = new_file(PASSPHRASE, &mut memory, random).unwrap();
    let locked = Locked::read(&file).unwrap();
    assert!(locked.open(&derived).ok().unwrap().is_empty());
    let other = locked.derive("correct horse", &mut memory).unwrap();
    assert!(locked.open(&other).is_err());
    let again = locked.derive(PASSPHRASE, &mut memory).unwrap();
    let file = with_network(&file, &again, ("Home", "secret"), random, None).unwrap();
    assert!(has(&file, &derived, "Home", "secret"));
    assert!(!document(&file, &derived).contains("<Times>"));

    let small = new_file(PASSPHRASE, &mut Lender::new(1), random);
    assert_eq!(small.err(), Some(KeepProblem::Memory));
}

#[test]
fn an_unusual_file_is_left_alone() {
    let file = FILES[0];
    let derived = derived(file);
    let refused = Some(KeepProblem::NotUnderstood);
    let save = |file: &[u8], name| with_network(file, &derived, (name, "a"), random, DATE).err();
    assert_eq!(save(file, "Ho\nme"), refused);
    assert_eq!(save(&file[..file.len() - 1], "Home"), refused);

    let is_changed = |from: &str, to: &str| {
        let locked = Locked::read(file).unwrap();
        let data = locked.content(&derived).ok().unwrap();
        let text = str::from_utf8(&data[Content::read(&data).unwrap().fields.len()..]);
        assert!(text.unwrap().contains(from), "{from}");
        let mut plain = Content::read(&data).unwrap().fields.to_vec();
        plain.extend(text.unwrap().replace(from, to).as_bytes());
        sealed(&locked, &derived, &plain, random, |book| {
            let network = edit::Network {
                joins: Joins::Pc,
                name: "Home",
                password: "secret",
                id: [1; 16],
                date: None,
            };
            edit::with_network(book, &network)
        })
        .is_ok()
    };
    assert!(is_changed("Root", "Root"));
    assert!(!is_changed("Root", "Other"));
    for value in ["true", "1", ""] {
        let value = format!("Protected=\"{value}\"");
        assert!(!is_changed("Protected=\"True\"", &value), "{value}");
    }
    assert!(!is_changed("</Value>", " </Value>"));
}

#[test]
fn a_file_does_not_grow_beyond_what_is_read() {
    let file = FILES[0];
    let derived = derived(file);
    let locked = Locked::read(file).unwrap();
    let data = locked.content(&derived).ok().unwrap();
    let mut bytes = vec![0; MAX_KEY_FILE];
    random(&mut bytes);
    let noise = Base64::encode_string(&bytes);
    let with_noise = |size: usize| {
        let mut plain = data.to_vec();
        plain.extend(format!("<!--{}-->", &noise[..size]).as_bytes());
        sealed(&locked, &derived, &plain, random, edit::unchanged)
    };
    let large = with_noise(MAX_KEY_FILE).unwrap();
    let new = with_network(&large, &derived, ("Home", "secret"), random, DATE);
    assert!(has(&new.unwrap(), &derived, "Home", "secret"));
    let larger = with_noise(noise.len());
    assert_eq!(larger.err(), Some(KeepProblem::TooLarge));
}

/// Another program reads what comes out: `EVOLOS_KDBX="file"`, or none for a
/// new one, `EVOLOS_PASSPHRASE=…` and `EVOLOS_KDBX_NEW="file"`.
#[test]
#[ignore = "needs a file"]
fn a_real_file_changes() {
    let of = |name| std::env::var(name).unwrap();
    let passphrase = of("EVOLOS_PASSPHRASE");
    let mut memory = Lender::new(1 << 18);
    let (file, derived) = match std::env::var("EVOLOS_KDBX") {
        Ok(name) => {
            let file = std::fs::read(name).unwrap();
            let locked = Locked::read(&file).unwrap();
            let derived = locked.derive(&passphrase, &mut memory).unwrap();
            (file, derived)
        }
        Err(_) => new_file(&passphrase, &mut memory, random).unwrap(),
    };
    let mut new = file;
    for password in ["old <&> password", "new <&> password"] {
        new = with_network(&new, &derived, ("Café & <1>", password), random, DATE).unwrap();
    }
    std::fs::write(of("EVOLOS_KDBX_NEW"), new).unwrap();
}
