//! Prints the issue that sharing a driver writes, here with an invented device:
//!
//! `cargo run --example driver -p evolos-sharing --target x86_64-pc-windows-gnu -- FILE`

use evolos_driver_files::SharedDriver;
use evolos_protocol::TriedDevice;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let file = arguments.next().expect("a file with a program");
    let driver = SharedDriver {
        device: TriedDevice {
            vendor: 0x04b8,
            product: 0x0202,
            name: "Receipt Printer".into(),
            works: arguments.next().is_none_or(|word| word != "untested"),
        },
        documents: "sys/dev/usb/printer.c, only the first 64 KiB\nSOURCE.TXT".into(),
        description: "Bit 5 of the status says that the paper is empty.\n\n\
                      ```\nGET_PORT_STATUS = 1\n```"
            .into(),
        guesses: "0x20, 500".into(),
        program: std::fs::read_to_string(file).expect("the file"),
    };
    match evolos_sharing::Contribution::of_driver(&driver) {
        Ok(made) => println!("{}", String::from_utf8_lossy(&made.issue())),
        Err(problem) => eprintln!("Not sent: {problem:?}"),
    }
}
