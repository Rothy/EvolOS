//! Prints the issue that sharing a driver writes, here with an invented device:
//!
//! `cargo run --example driver -p evolos-sharing --target x86_64-pc-windows-gnu -- FILE`
//!
//! `untested`, `pci` and `alone`, without documents, can follow the file.

use evolos_driver_files::SharedDriver;
use evolos_protocol::{Bus, TriedDevice};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let file = arguments.next().expect("a file with a program");
    let words: Vec<String> = arguments.collect();
    let has = |wanted: &str| words.iter().any(|word| word == wanted);
    let documents = "sys/dev/usb/printer.c, only the first 64 KiB\nsys/dev/usb/usb.h";
    let guesses = "0x20, 500";
    let driver = SharedDriver {
        device: TriedDevice {
            bus: if has("pci") { Bus::Pci } else { Bus::Usb },
            vendor: 0x04b8,
            product: 0x0202,
            name: "Receipt Printer".into(),
            works: !has("untested"),
            evolos: "0.8.0".into(),
        },
        documents: if has("alone") { "" } else { documents }.into(),
        description: "Bit 5 of the status says that the paper is empty.\n\n\
                      ```\nGET_PORT_STATUS = 1\n```"
            .into(),
        guesses: if has("alone") { "" } else { guesses }.into(),
        program: std::fs::read_to_string(file).expect("the file"),
    };
    match evolos_sharing::Contribution::of_driver(&driver) {
        Ok(made) => println!("{}", String::from_utf8_lossy(&made.issue())),
        Err(problem) => eprintln!("Not sent: {problem:?}"),
    }
}
