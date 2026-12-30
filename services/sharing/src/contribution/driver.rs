use super::{CONSENT, Contribution, HEAD, block, fence, titled};
use alloc::{format, string::String};
use evolos_driver_files::SharedDriver;
use evolos_protocol::SharingProblem;

const DRIVER: &str = "<!-- evolos:driver:1 -->";

impl Contribution {
    /// Each file of the driver has a section of its own.
    pub fn of_driver(driver: &SharedDriver) -> Result<Contribution, SharingProblem> {
        let files = driver.files()?;
        let mut body: String = [DRIVER, HEAD].concat();
        let fence = fence(files.iter().map(|file| &*file.text));
        for file in &files {
            if file.name == "program.js" {
                evolos_driver::check_for(driver.device.bus, &file.text)
                    .map_err(|_| SharingProblem::Driver)?;
            }
            let language = file.name.rsplit('.').next().unwrap_or_default();
            body += &format!("## `{}`\n\n", file.name);
            body += &block(language, &file.text, &fence);
        }
        body += CONSENT;
        let title = titled("Driver", &[&driver.title()]);
        Contribution { title, body }.if_short()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::{Bus, MAX_ISSUE, TriedDevice};

    fn driver() -> SharedDriver {
        SharedDriver {
            device: TriedDevice {
                bus: Bus::Usb,
                vendor: 0x04b8,
                product: 0x0202,
                name: "Receipt Printer".into(),
                works: true,
                evolos: "0.8.0".into(),
            },
            documents: "sys/dev/usb/a.c".into(),
            description: "Byte 0 says it.\n````\n## `program.js`".into(),
            guesses: String::new(),
            program: include_str!("../../../workshop/src/example.js").into(),
        }
    }

    #[test]
    fn every_file_has_its_own_section() {
        let made = Contribution::of_driver(&driver()).ok().unwrap();
        assert_eq!(made.title, "Driver: Receipt Printer (04b8:0202)");
        let mut rest = &*made.body;
        for file in driver().files().ok().unwrap() {
            let language = file.name.split_once('.').unwrap().1;
            let section = format!(
                "\n\n## `{}`\n\n`````{language}\n{}\n`````",
                file.name, file.text
            );
            let (_, after) = rest.split_once(&section).expect("the section");
            rest = after;
        }
        assert_eq!(rest, format!("\n\n{CONSENT}"));
        assert!(made.body.starts_with(&[DRIVER, HEAD].concat()));
    }

    #[test]
    fn only_what_evolos_can_run_is_sent() {
        for program in [
            "",
            "Hello",
            "function start() {}",
            "function start() { files.read(\"a\"); }\nfunction round() {}",
        ] {
            let program = program.into();
            let made = Contribution::of_driver(&SharedDriver {
                program,
                ..driver()
            });
            assert_eq!(made.err(), Some(SharingProblem::Driver));
        }
    }

    #[test]
    fn a_long_driver_is_refused_and_not_cut() {
        let long = |letters: usize| {
            let mut driver = driver();
            driver.program += &format!("// {}", "x".repeat(letters));
            Contribution::of_driver(&driver)
        };
        let rest = MAX_ISSUE - long(0).ok().unwrap().body.chars().count();
        // The space at the end goes away as long as nothing follows it.
        assert!(long(rest - 1).is_ok());
        assert_eq!(long(rest).err(), Some(SharingProblem::TooLong));
    }
}
