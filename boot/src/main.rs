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
    // Otherwise the firmware restarts the PC after five minutes.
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
    println!("Preview running from a USB stick. Nothing is written to your disks.");
    println!();
    show_info();
    println!();
    println!("Type 'help' and press Enter.");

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
        "help" | "?" => {
            println!("Commands:");
            println!("  info      Show hardware");
            println!("  clear     Clear the screen");
            println!("  reboot    Restart the PC");
            println!("  shutdown  Turn off the PC");
        }
        "info" => show_info(),
        "clear" => system::with_stdout(|stdout| {
            let _ = stdout.clear();
        }),
        "reboot" => runtime::reset(ResetType::COLD, Status::SUCCESS, None),
        "shutdown" | "exit" => runtime::reset(ResetType::SHUTDOWN, Status::SUCCESS, None),
        _ => {
            println!("No language model connected yet. That will come in a later version.");
            println!("Type 'help' to see what already works.");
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
    println!("Processor:    {}", cpu_name().trim());
    match memory_mib() {
        Some(mib) => println!("Memory:       {mib} MB"),
        None => println!("Memory:       unknown"),
    }
    match resolution() {
        Some((width, height)) => println!("Display:      {width} x {height}"),
        None => println!("Display:      text output only"),
    }
    println!(
        "Firmware:     {} (UEFI {})",
        system::firmware_vendor(),
        system::uefi_revision()
    );
    println!("Secure Boot:  {}", secure_boot());
    match network_cards() {
        0 => println!("Network:      not started by the firmware"),
        count => {
            println!("Network:      {count} interface(s) provided by the firmware")
        }
    }
}

fn cpu_name() -> String {
    #[allow(unused_unsafe)]
    let cpuid = |leaf| unsafe { __cpuid(leaf) };
    if cpuid(0x8000_0000).eax < 0x8000_0004 {
        return String::from("unknown");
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
    // SAFETY: Read-only access. Opening it exclusively would take the screen
    // away from the text console on some firmware.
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
        Ok((value, _)) if value.first() == Some(&1) => "on",
        Ok(_) => "off",
        Err(_) => "not available",
    }
}

fn network_cards() -> usize {
    boot::locate_handle_buffer(SearchType::ByProtocol(&SimpleNetwork::GUID))
        .map(|handles| handles.len())
        .unwrap_or(0)
}
