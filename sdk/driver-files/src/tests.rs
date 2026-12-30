use super::*;

fn tester() -> SharedDriver {
    SharedDriver {
        device: TriedDevice {
            bus: Bus::Usb,
            vendor: 0x08e6,
            product: 0x4433,
            name: "Acme Card Reader".into(),
            works: true,
            evolos: "0.8.0".into(),
        },
        documents: "sys/dev/usb/a.c\nsys/dev/usb/b.h, only the first 40 KiB".into(),
        description: "It has one endpoint, `a.c` line 7.".into(),
        guesses: "0x4434, 0xABcd".into(),
        program: "function start() {}\nfunction round() {}\n".into(),
    }
}

fn file(driver: &SharedDriver, name: &str) -> String {
    let mut files = driver.files().ok().unwrap().into_iter();
    files.find(|file| file.name == name).unwrap().text
}

#[test]
fn a_driver_becomes_four_files() {
    let driver = tester();
    assert_eq!(
        file(&driver, "driver.toml"),
        "name = \"acme-card-reader\"\nmemory_mib = 16\nrights = [\"device\"]\nprovides = []\n\n\
         [[match]]\nbus = \"usb\"\nvendor = \"08e6\"\ndevice = \"4433\"\nstatus = \"tested\""
    );
    let program = file(&driver, "program.js");
    assert_eq!(program, "function start() {}\nfunction round() {}");
    let sources = file(&driver, "SOURCES.md");
    for part in [
        "\n- [`sys/dev/usb/a.c`](https://github.com/freebsd/freebsd-src/blob/main/sys/dev/usb/a.c) \
         of FreeBSD\n- [`sys/dev/usb/b.h`]",
        "b.h) of FreeBSD, only the first 40 KiB\n\n## How the device works\n\nIt has",
        "none of the documents: `0x4434`, `0xABcd`.",
    ] {
        assert!(sources.contains(part), "{sources}");
    }
    assert_eq!(
        file(&driver, "REPORT.md"),
        "# Report\n\n- **Device:** `Acme Card Reader`\n- **Id:** `08e6:4433`\n\
         - **EvolOS:** 0.8.0\n- **Result:** A person used this driver with this device and \
         confirmed that it works."
    );
    assert_eq!(driver.title(), "Acme Card Reader (08e6:4433)");
}

#[test]
fn a_camera_needs_an_evolos_that_knows_cameras() {
    let mut driver = tester();
    driver.program = "function start() { camera.modes([]); }\nfunction begin() {}\n".into();
    let manifest = file(&driver, "driver.toml");
    assert!(
        manifest.contains("provides = []\ninterface = 2\n\n[[match]]"),
        "{manifest}"
    );
}

#[test]
fn a_driver_for_pci_also_has_memory_for_its_device() {
    let mut driver = tester();
    driver.device.bus = Bus::Pci;
    driver.device.name = String::new();
    assert_eq!(
        file(&driver, "driver.toml"),
        "name = \"pci-device\"\nmemory_mib = 16\nrights = [\"device\", \"device-memory\"]\n\
         provides = []\n\n[[match]]\nbus = \"pci\"\nvendor = \"08e6\"\ndevice = \"4433\"\n\
         status = \"tested\""
    );
    assert_eq!(driver.title(), "PCI device (08e6:4433)");
}

#[test]
fn only_a_person_makes_it_tested() {
    let mut driver = tester();
    driver.device.works = false;
    assert!(file(&driver, "driver.toml").ends_with("status = \"untested\""));
    assert!(file(&driver, "REPORT.md").ends_with(UNKNOWN));
    assert!(!TriedDevice::default().works);
}

#[test]
fn nobody_guesses_the_version() {
    for version in [
        "",
        "0.8",
        "0.8.0.1",
        "0.8.0-rc",
        "0.8.x",
        "0.8.123456",
        "0..8",
    ] {
        let mut driver = tester();
        driver.device.evolos = version.into();
        assert_eq!(
            driver.files().err(),
            Some(SharingProblem::Driver),
            "{version}"
        );
    }
}

#[test]
fn the_parts_come_together_again() {
    let mut driver = tester();
    driver.program = "// ä€😀\n".repeat(1000);
    let requests = driver.requests(7);
    let mut arrived = SharedDriver::default();
    let count = requests.len();
    for (number, request) in (1..).zip(requests) {
        let SharingRequest::Driver { id: 7, part, last } = request else {
            panic!("{request:?}");
        };
        assert_eq!(last, number == count);
        arrived.add(part).unwrap();
    }
    assert_eq!(arrived, driver);
}

#[test]
fn a_driver_without_a_description_has_no_files() {
    let refused = |change: fn(&mut SharedDriver)| {
        let mut driver = tester();
        change(&mut driver);
        driver.files().err()
    };
    let problem = Some(SharingProblem::Driver);
    assert_eq!(refused(|it| it.description = "\n".into()), problem);
    assert_eq!(refused(|it| it.program.clear()), problem);
    assert_eq!(refused(|it| it.device = TriedDevice::default()), problem);
}

#[test]
fn a_model_can_have_worked_from_what_it_knows() {
    for documents in ["", " \n\u{200b}\n"] {
        let driver = SharedDriver {
            documents: documents.into(),
            guesses: String::new(),
            ..tester()
        };
        let files = driver.files().unwrap();
        let start = "# Sources\n\nA model wrote the program in the workshop of EvolOS from what it \
                     knows, without documents.\n\n## How the device works\n\n";
        assert!(files.iter().any(|file| file.text.starts_with(start)));
    }
}

#[test]
fn nothing_is_cut() {
    let mut driver = tester();
    driver.program = "x".repeat(MAX_SOURCE);
    assert!(driver.files().is_ok());
    let more = DriverPart::Program("x".into());
    assert_eq!(driver.add(more), Err(SharingProblem::TooLong));
    driver.program.push('x');
    assert_eq!(driver.files().err(), Some(SharingProblem::TooLong));
    let mut driver = tester();
    driver.description = "x".repeat(LONGEST_SOURCES);
    assert_eq!(driver.files().err(), Some(SharingProblem::TooLong));
}

#[test]
fn nothing_is_hidden() {
    let mut driver = tester();
    driver.program = "\r\n// ä\r\nlet a;\t\r\n".into();
    assert_eq!(file(&driver, "program.js"), "// ä\nlet a;");
    driver.description = "a\u{202e}b\u{e000}\u{7}\r\nc\n".into();
    assert!(file(&driver, "SOURCES.md").contains("works\n\nab\nc\n"));
    for hidden in ["\u{202e}", "\u{e000}", "\u{7}", "\r", "\u{2028}"] {
        let mut driver = driver.clone();
        driver.program = format!("let a;{hidden} let b;");
        assert_eq!(driver.files().err(), Some(SharingProblem::Driver));
    }
    driver.device.name = "`A`\n# B\u{200b}".into();
    let report = file(&driver, "REPORT.md");
    assert!(report.contains("- **Device:** `'A' # B`\n"), "{report}");
}

#[test]
fn only_a_plain_path_leads_to_freebsd() {
    let mut driver = tester();
    driver.documents = "sys/dev/a.c](https://example.com)".into();
    assert!(!file(&driver, "SOURCES.md").contains("freebsd"));
}

#[test]
fn every_device_gives_a_good_name() {
    for (device, name) in [
        (
            "CP2102 USB to UART Bridge Controller",
            "cp2102-usb-to-uart-bridge-contro",
        ),
        ("3com", "usb-3com"),
        ("../../x\"\n", "x"),
        ("羊", "usb-device"),
        ("", "usb-device"),
        (
            "abcdefghijklmnopqrstuvwxyzabcde fg",
            "abcdefghijklmnopqrstuvwxyzabcde",
        ),
    ] {
        assert_eq!(name_from(device, "usb"), name);
    }
}
