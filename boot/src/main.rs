#![no_std]
#![no_main]

extern crate alloc;

use alloc::string::String;
use core::arch::x86_64::__cpuid;
use uefi::boot::{self, MemoryType, OpenProtocolAttributes, OpenProtocolParams, SearchType};
use uefi::mem::memory_map::MemoryMap;
use uefi::prelude::*;
use uefi::proto::console::gop::GraphicsOutput;
use uefi::proto::console::text::{Color, Key};
use uefi::proto::network::snp::SimpleNetwork;
use uefi::runtime::{self, ResetType, VariableVendor};
use uefi::{print, println, system, Identify};

const MAX_INPUT: usize = 200;

#[entry]
fn main() -> Status {
    // Die Firmware startet den PC sonst nach fünf Minuten neu.
    let _ = boot::set_watchdog_timer(0, 0x10000, None);
    system::with_stdin(|stdin| {
        let _ = stdin.reset(false);
    });
    system::with_stdout(|stdout| {
        let _ = stdout.clear();
        let _ = stdout.enable_cursor(true);
    });

    color(Color::LightCyan);
    println!("EvolOS {}", env!("CARGO_PKG_VERSION"));
    color(Color::LightGray);
    println!("Vorschau vom USB-Stick. Es wird nichts auf Festplatten geschrieben.");
    println!();
    show_info();
    println!();
    println!("Tippe 'hilfe' und druecke Enter.");

    loop {
        println!();
        color(Color::LightGreen);
        print!("ai> ");
        color(Color::White);
        let input = read_line();
        color(Color::LightGray);
        run_command(input.trim());
    }
}

fn run_command(input: &str) {
    match input.to_ascii_lowercase().as_str() {
        "" => {}
        "hilfe" | "help" | "?" => {
            println!("Befehle:");
            println!("  info      Hardware anzeigen");
            println!("  leeren    Bildschirm leeren");
            println!("  neustart  PC neu starten");
            println!("  aus       PC ausschalten");
        }
        "info" => show_info(),
        "leeren" | "clear" => system::with_stdout(|stdout| {
            let _ = stdout.clear();
        }),
        "neustart" | "reboot" => runtime::reset(ResetType::COLD, Status::SUCCESS, None),
        "aus" | "exit" => runtime::reset(ResetType::SHUTDOWN, Status::SUCCESS, None),
        _ => {
            println!("Noch kein Sprachmodell verbunden. Das kommt in einer spaeteren Version.");
            println!("Mit 'hilfe' siehst du, was schon geht.");
        }
    }
}

fn read_line() -> String {
    let mut line = String::new();
    loop {
        match read_key() {
            Some(Key::Printable(key)) => match char::from(key) {
                '\r' | '\n' => {
                    println!();
                    return line;
                }
                '\u{8}' | '\u{7f}' => {
                    if line.pop().is_some() {
                        print!("\u{8} \u{8}");
                    }
                }
                c if !c.is_control() && line.chars().count() < MAX_INPUT => {
                    line.push(c);
                    print!("{c}");
                }
                _ => {}
            },
            Some(Key::Special(_)) => {}
            None => boot::stall(core::time::Duration::from_millis(10)),
        }
    }
}

fn read_key() -> Option<Key> {
    system::with_stdin(|stdin| stdin.read_key().ok().flatten())
}

fn color(foreground: Color) {
    system::with_stdout(|stdout| {
        let _ = stdout.set_color(foreground, Color::Black);
    });
}

fn show_info() {
    println!("Prozessor:       {}", cpu_name().trim());
    match memory_mib() {
        Some(mib) => println!("Arbeitsspeicher: {mib} MB"),
        None => println!("Arbeitsspeicher: unbekannt"),
    }
    match resolution() {
        Some((width, height)) => println!("Bildschirm:      {width} x {height}"),
        None => println!("Bildschirm:      nur Textausgabe"),
    }
    println!(
        "Firmware:        {} (UEFI {})",
        system::firmware_vendor(),
        system::uefi_revision()
    );
    println!("Secure Boot:     {}", secure_boot());
    match network_cards() {
        0 => println!("Netzwerk:        von der Firmware nicht gestartet"),
        count => {
            println!("Netzwerk:        {count} Schnittstelle(n) von der Firmware bereitgestellt")
        }
    }
}

fn cpu_name() -> String {
    #[allow(unused_unsafe)]
    let cpuid = |leaf| unsafe { __cpuid(leaf) };
    if cpuid(0x8000_0000).eax < 0x8000_0004 {
        return String::from("unbekannt");
    }
    let mut name = String::new();
    for leaf in 0x8000_0002..=0x8000_0004u32 {
        let part = cpuid(leaf);
        for register in [part.eax, part.ebx, part.ecx, part.edx] {
            for byte in register.to_le_bytes() {
                if byte != 0 {
                    name.push(char::from(byte));
                }
            }
        }
    }
    name
}

fn memory_mib() -> Option<u64> {
    let map = boot::memory_map(MemoryType::LOADER_DATA).ok()?;
    let pages: u64 = map
        .entries()
        .filter(|entry| {
            !matches!(
                entry.ty,
                MemoryType::RESERVED
                    | MemoryType::UNUSABLE
                    | MemoryType::MMIO
                    | MemoryType::MMIO_PORT_SPACE
            )
        })
        .map(|entry| entry.page_count)
        .sum();
    Some(pages * 4096 / (1024 * 1024))
}

fn resolution() -> Option<(usize, usize)> {
    let handle = boot::get_handle_for_protocol::<GraphicsOutput>().ok()?;
    let params = OpenProtocolParams {
        handle,
        agent: boot::image_handle(),
        controller: None,
    };
    // SAFETY: Nur lesender Zugriff. Exklusives Öffnen würde der Textkonsole
    // auf mancher Firmware den Bildschirm wegnehmen.
    let gop = unsafe {
        boot::open_protocol::<GraphicsOutput>(params, OpenProtocolAttributes::GetProtocol)
    }
    .ok()?;
    Some(gop.current_mode_info().resolution())
}

fn secure_boot() -> &'static str {
    let mut buffer = [0u8; 1];
    match runtime::get_variable(
        cstr16!("SecureBoot"),
        &VariableVendor::GLOBAL_VARIABLE,
        &mut buffer,
    ) {
        Ok((value, _)) if value.first() == Some(&1) => "an",
        Ok(_) => "aus",
        Err(_) => "nicht vorhanden",
    }
}

fn network_cards() -> usize {
    boot::locate_handle_buffer(SearchType::ByProtocol(&SimpleNetwork::GUID))
        .map(|handles| handles.len())
        .unwrap_or(0)
}
