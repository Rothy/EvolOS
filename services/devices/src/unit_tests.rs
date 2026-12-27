use evolos_device::PublicKey;
use evolos_fake_device::random;
use evolos_protocol::{DevicesEvent, DevicesRequest, UnitInfo};
use std::time::Duration;

use crate::{Center, Devices, Effect, tests::address};

const LAMP: PublicKey = PublicKey([9; 32]);

fn ask(center: &mut Center, request: DevicesRequest) -> Option<UnitInfo> {
    let effects = center.chat(request, Duration::ZERO);
    let [Effect::Chat(DevicesEvent::Unit(unit))] = &effects[..] else {
        panic!("{effects:?}");
    };
    unit.clone()
}

fn named(name: &str) -> Option<UnitInfo> {
    Some(UnitInfo { name: name.into() })
}

/// With a lamp that was paired before anybody thought of a unit.
fn center() -> Center {
    let mut center = Center::new(random);
    assert_eq!(center.loaded(&[], true), Ok(true));
    let place = [address("192.168.1.40:48630")];
    center.devices.add(LAMP, "Lamp", &place).unwrap();
    center
}

#[test]
fn a_unit_takes_along_what_is_paired_and_survives_a_restart() {
    let mut center = center();
    let before = center.devices.save();
    assert_eq!(before[0], 1, "an older EvolOS still reads it");
    let start = |name: &str| DevicesRequest::StartUnit(name.into());
    assert_eq!(
        ask(&mut center, start(" Zuhause bei Jörg ")),
        named("Zuhause bei Jörg")
    );
    assert_eq!(ask(&mut center, start("Other")), named("Zuhause bei Jörg"));
    let rename = DevicesRequest::RenameUnit("Workshop".into());
    assert_eq!(ask(&mut center, rename), named("Workshop"));

    let saved = center.devices.save();
    let mut later = Center::new(random);
    assert_eq!(later.loaded(&saved, true), Ok(true));
    assert_eq!(later.devices.save(), saved);
    assert_eq!(later.devices.names(), [(LAMP, "Lamp".into())]);
    assert_eq!(later.own_key(), center.own_key());
    let shown = later.chat_connected(Duration::ZERO);
    assert!(matches!(shown[0], Effect::Chat(DevicesEvent::Folders(_))));
    assert_eq!(
        shown[1],
        Effect::Chat(DevicesEvent::Unit(named("Workshop")))
    );

    assert_eq!(ask(&mut later, DevicesRequest::EndUnit), None);
    assert_eq!(later.devices.save(), before, "the devices stay");
}

#[test]
fn a_name_has_to_be_one() {
    let mut center = center();
    let long = "x".repeat(41);
    for name in ["", "  ", "two\nlines", &long] {
        assert_eq!(
            ask(&mut center, DevicesRequest::StartUnit(name.into())),
            None
        );
    }
    ask(&mut center, DevicesRequest::StartUnit("Home".into()));
    for name in ["", &long] {
        let rename = DevicesRequest::RenameUnit(name.into());
        assert_eq!(ask(&mut center, rename), named("Home"));
    }
    let mut without = Center::new(|_| false);
    without.loaded(&[], true).unwrap();
    assert_eq!(
        ask(&mut without, DevicesRequest::StartUnit("Home".into())),
        None
    );
}

#[test]
fn a_damaged_unit_is_never_written_over() {
    let mut center = center();
    ask(&mut center, DevicesRequest::StartUnit("Home".into()));
    let saved = center.devices.save();
    for data in [
        saved[..saved.len() - 1].to_vec(),
        [&saved[..], &[0]].concat(),
        [&[3], &saved[1..]].concat(),
        // The number of the active manager begins with 1.
        [&saved[..saved.len() - 1], &[0]].concat(),
    ] {
        assert!(Devices::default().load(&data).is_err());
    }
}
