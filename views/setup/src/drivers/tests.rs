use evolos_elements::font::Fonts;
use evolos_protocol::PciRange;

use super::{listed::Search, *};
use crate::{Known, OwnModel, Section};
use alloc::vec;

pub(super) const READER: DeviceIds = DeviceIds::usb(8, 1);
pub(super) const SIZE: (i32, i32) = (1366, 768);

/// What a person can do with devices and drivers, from top to bottom.
pub(super) fn actions(setup: &mut Setup, size: (i32, i32)) -> Vec<Action> {
    if setup.section() != Section::Hardware {
        setup.open(Section::Hardware);
    }
    let known = Known {
        cells: &[],
        model: OwnModel::Missing,
        has_keyboard: true,
        is_operated: false,
    };
    setup.view(&mut Fonts::new(), size, &known);
    let all = setup.stops.iter().map(|stop| stop.action);
    let is_here = |action: &Action| {
        matches!(
            action,
            Action::OpenCamera(_)
                | Action::Build(_)
                | Action::StartAgain(_)
                | Action::LookForDriver(_)
                | Action::LoadDriver(_)
                | Action::ShareDriver(_)
                | Action::RemoveDriver(_)
                | Action::Agree
                | Action::Cancel
        )
    };
    all.filter(is_here).collect()
}

#[test]
fn a_device_without_a_driver_leads_to_the_workshop() {
    let device = |product, port| UsbDevice {
        place: vec![1, port],
        product,
        ..UsbDevice::default()
    };
    let mut view = Setup::default();
    for old in [None, Some(device(1, 1)), None] {
        view.unused(old);
    }
    view.all_arrived();
    for new in [device(1, 1), device(2, 2), device(2, 3)] {
        view.unused(Some(new));
    }
    view.all_arrived();
    for size in [SIZE, (320, 200)] {
        let builds = [0, 1, 2].map(Action::Build);
        assert!(actions(&mut view, size).starts_with(&builds));
    }
    assert_eq!(view.without_driver(1), Some(&device(2, 2)));
    assert_eq!(view.without_driver(3), None);
    assert_eq!(view.place_of(&device(2, 3)), Some(&[1, 3][..]));
    assert_eq!(view.place_of(&device(2, 9)), Some(&[1, 2][..]));
    assert_eq!(view.place_of(&device(3, 1)), None);
    view.in_workshop(Some(device(1, 7)));
    view.act(Action::Build(0));
}

#[test]
fn a_camera_can_be_opened_or_get_an_own_driver() {
    let device = |product, class| UsbDevice {
        place: vec![1, 1],
        vendor: 8,
        product,
        classes: vec![class],
        ..UsbDevice::default()
    };
    let mut view = Setup::default();
    view.unused(Some(device(1, 0x0E_0200)));
    view.unused(Some(device(2, 0xFF_0000)));
    view.all_arrived();
    assert_eq!(view.cameras().count(), 1);
    let first = [Action::OpenCamera(0), Action::Build(0), Action::Build(1)];
    for size in [SIZE, (320, 200)] {
        assert!(actions(&mut view, size).starts_with(&first));
    }
    view.act(Action::OpenCamera(0));
    // Then the person has a program for it that they want to use.
    view.show_drivers(vec![], vec![Some(DriverState::Running), None]);
    assert_eq!(view.cameras().count(), 0);
    let first = [Action::Build(0), Action::Build(1)];
    assert!(actions(&mut view, SIZE).starts_with(&first));
}

#[test]
fn a_camera_with_an_own_driver_can_be_opened_while_it_runs() {
    let mut view = Setup::default();
    view.unused(Some(UsbDevice {
        place: vec![1, 1],
        vendor: 8,
        product: 1,
        classes: vec![0xFF_0000],
        ..UsbDevice::default()
    }));
    view.all_arrived();
    for (state, is_camera, can_open) in [
        (DriverState::Running, true, true),
        (DriverState::Running, false, false),
        (DriverState::Failed, true, false),
        (DriverState::OnTrial, true, false),
    ] {
        let kept = KeptDriver {
            is_camera,
            device: TriedDevice {
                vendor: 8,
                product: 1,
                ..TriedDevice::default()
            },
            origin: None,
            note: None,
            share: None,
        };
        view.show_drivers(vec![kept], vec![Some(state)]);
        let actions = actions(&mut view, SIZE);
        assert_eq!(actions.contains(&Action::OpenCamera(0)), can_open);
        assert!(actions.contains(&Action::Build(0)), "a better one");
        assert_eq!(view.cameras().count(), usize::from(can_open));
    }
}

#[test]
fn a_pci_device_gets_an_own_driver_or_one_from_the_list() {
    let card = UsbDevice {
        place: vec![0, 1, 8],
        vendor: 8,
        product: 1,
        pci: Some(PciRange::default()),
        ..UsbDevice::default()
    };
    let mut view = Setup::default();
    view.show_listed(Search::Ready, Vec::new());
    view.unused(Some(card.clone()));
    view.all_arrived();
    for size in [SIZE, (320, 200)] {
        let all = actions(&mut view, size);
        let both = [Action::LookForDriver(0), Action::Build(0)];
        assert!(all.starts_with(&both), "{all:?}");
    }
    // Without a key nobody can sign a driver.
    view.show_listed(Search::Impossible, Vec::new());

    let reader = UsbDevice {
        product: 2,
        ..UsbDevice::default()
    };
    for device in [None, Some(card.clone()), Some(reader)] {
        view.unused(device);
    }
    view.all_arrived();
    let order = [1, 0].map(Action::Build);
    let all = actions(&mut view, SIZE);
    let builds: Vec<_> = all
        .iter()
        .filter(|it| matches!(it, Action::Build(_)))
        .collect();
    assert_eq!(builds, order.each_ref(), "USB first");
    for device in [None, Some(card.clone())] {
        view.unused(device);
    }
    view.all_arrived();

    let driver = |bus| KeptDriver {
        is_camera: false,
        device: TriedDevice {
            bus,
            vendor: 8,
            product: 1,
            ..TriedDevice::default()
        },
        origin: None,
        note: None,
        share: None,
    };
    let remove = Action::RemoveDriver(card.ids());
    view.show_drivers(vec![driver(Bus::Usb)], vec![None]);
    assert!(!actions(&mut view, SIZE).contains(&remove));
    view.show_drivers(vec![driver(Bus::Pci)], vec![Some(DriverState::Running)]);
    assert!(actions(&mut view, SIZE).starts_with(&[Action::Build(0), remove]));
    let (title, _) = view.remove_driver_text(card.ids());
    assert_eq!(title, "Remove the driver for PCI device 0008:0001?");
}

#[test]
fn a_driver_that_a_person_keeps_is_shown_with_its_device() {
    let kept = |product, share| KeptDriver {
        is_camera: false,
        device: TriedDevice {
            bus: Bus::Usb,
            vendor: 8,
            product,
            name: "Reader".into(),
            works: true,
            evolos: String::new(),
        },
        origin: None,
        note: None,
        share,
    };
    let device = |product| UsbDevice {
        place: vec![1, 1],
        vendor: 8,
        product,
        ..UsbDevice::default()
    };
    let mut view = Setup::default();
    view.show_drivers(vec![kept(1, None)], vec![]);
    let remove = Action::RemoveDriver(READER);
    for size in [SIZE, (320, 200)] {
        assert!(actions(&mut view, size).starts_with(&[remove]));
    }
    view.unused(Some(device(1)));
    view.unused(Some(device(2)));
    view.all_arrived();
    let builds = [Action::Build(0), Action::Build(1)];
    for (state, first) in [
        (DriverState::Running, vec![builds[0], remove, builds[1]]),
        (DriverState::Waiting, vec![builds[0], remove, builds[1]]),
        (
            DriverState::Failed,
            vec![Action::StartAgain(0), builds[0], remove, builds[1]],
        ),
    ] {
        view.show_drivers(vec![kept(1, None)], vec![Some(state), None]);
        for size in [SIZE, (320, 200)] {
            assert!(actions(&mut view, size).starts_with(&first), "{state:?}");
        }
    }

    view.act(remove);
    let (title, _) = view.remove_driver_text(READER);
    assert_eq!(title, "Remove the driver for Reader?");
    view.act(Action::Cancel);
    assert_eq!(view.take_removed(), None);
    view.act(remove);
    view.act(Action::Agree);
    assert_eq!(view.take_removed(), Some(READER));
    assert_eq!(view.take_removed(), None);
    assert_eq!(view.question, None);
    view.act(remove);
    view.show_drivers(vec![], vec![]);
    assert_eq!(view.question, None, "it is gone already");
}

#[test]
fn a_kept_driver_can_be_shared_from_its_device() {
    let kept = |note: Option<&str>, share| KeptDriver {
        is_camera: false,
        device: TriedDevice {
            vendor: 8,
            product: 1,
            name: "Reader".into(),
            ..TriedDevice::default()
        },
        origin: None,
        note: note.map(Into::into),
        share,
    };
    let share = Action::ShareDriver(READER);
    let remove = Action::RemoveDriver(READER);
    let mut view = Setup::default();
    view.show_drivers(vec![kept(None, Some("Share"))], vec![]);
    for size in [SIZE, (320, 200)] {
        assert!(actions(&mut view, size).starts_with(&[share, remove]));
    }
    view.act(share);
    assert_eq!(
        (view.take_shared(), view.take_shared()),
        (Some(READER), None)
    );
    assert_eq!(view.question, None, "the program asks");
    view.unused(Some(UsbDevice {
        place: vec![1, 1],
        vendor: 8,
        product: 1,
        ..UsbDevice::default()
    }));
    view.all_arrived();
    view.show_drivers(
        vec![kept(None, Some("Share"))],
        vec![Some(DriverState::Running)],
    );
    let first = [Action::Build(0), share, remove];
    assert!(actions(&mut view, SIZE).starts_with(&first));
    view.show_drivers(
        vec![kept(Some("Shared as number 7"), None)],
        vec![Some(DriverState::Running)],
    );
    assert!(actions(&mut view, SIZE).starts_with(&[Action::Build(0), remove]));
}

#[test]
fn a_device_is_shown_once() {
    let at_usb = |port, product| UsbDevice {
        place: vec![1, port],
        vendor: 8,
        product,
        ..UsbDevice::default()
    };
    let report = "EvolOS hardware report 1\n\
        \nNo driver yet\nSound: Intel, 8086:a348, PCI 00:1f.3\nCard reader: 0008:0001, USB 1-2\n\
        Card reader: 0008:0001, USB 1-2.1\n\
        \nWith a driver\nKeyboard: USB 1-3, used as keyboard\nWebcam: Cam, 0008:0002, USB 1-4\n";
    let mut view = Setup::default();
    view.hardware(report, true);
    assert_eq!(view.missing_drivers(), Some(3));
    assert_eq!(actions(&mut view, SIZE), []);
    view.unused(Some(at_usb(2, 1)));
    view.unused(Some(at_usb(4, 2)));
    view.all_arrived();
    for (state, missing) in [
        (None, 3),
        (Some(DriverState::Failed), 3),
        (Some(DriverState::Running), 2),
    ] {
        view.show_drivers(vec![], vec![state, None]);
        assert_eq!(view.missing_drivers(), Some(missing));
    }
    for (detail, runs) in [
        ("0008:0001, USB 1-2", Some(true)),
        ("0008:0002, USB 1-4", Some(false)),
        ("0008:0001, USB 1-2.1", None),
        ("8086:a348, PCI 00:1f.3", None),
        ("", None),
    ] {
        assert_eq!(view.runs_at(detail), runs, "{detail}");
    }
}

/// What the AI does with the name of a device is what its buttons do.
#[test]
fn a_device_is_found_by_its_name() {
    use crate::DriverWish::{Build, Remove, Start};
    let device = |product, port, name: &str| UsbDevice {
        place: vec![1, port],
        vendor: 8,
        product,
        name: name.into(),
        ..UsbDevice::default()
    };
    let kept = |product, name: &str| KeptDriver {
        is_camera: false,
        device: TriedDevice {
            vendor: 8,
            product,
            name: name.into(),
            ..TriedDevice::default()
        },
        origin: None,
        note: None,
        share: None,
    };
    let mut view = Setup::default();
    for new in [
        device(1, 1, "Card Reader"),
        device(1, 2, "Card Reader"),
        device(2, 3, "Card Printer"),
    ] {
        view.unused(Some(new));
    }
    view.all_arrived();
    let states = vec![Some(DriverState::Running), Some(DriverState::Failed), None];
    view.show_drivers(vec![kept(1, "Card Reader"), kept(9, "Old scale")], states);

    let (reader, shown) = view.device_called("card reader").unwrap();
    assert_eq!((reader, shown.as_str()), (READER, "Card Reader"));
    let several = view.device_called("card").unwrap_err();
    assert!(several.contains("Card Reader, Card Printer"), "{several}");
    for name in ["", "?", "Webcam"] {
        assert!(view.device_called(name).is_err());
    }

    let (printer, _) = view.device_called("printer").unwrap();
    let (scale, _) = view.device_called("scale").unwrap();
    for (ids, wish, expected) in [
        (reader, Build, Some(Action::Build(0))),
        (reader, Start, Some(Action::StartAgain(1))),
        (reader, Remove, Some(Action::RemoveDriver(reader))),
        (printer, Build, Some(Action::Build(2))),
        (printer, Start, None),
        (printer, Remove, None),
        (scale, Build, None),
        (scale, Start, None),
        // It is not connected, but its driver is there.
        (scale, Remove, Some(Action::RemoveDriver(scale))),
    ] {
        assert_eq!(
            view.driver_button(ids, wish).ok(),
            expected,
            "{ids:?} {wish:?}"
        );
    }
}
