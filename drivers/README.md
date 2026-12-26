# Drivers

Each driver is a program in its own cell. It reaches only its device and the cells it is connected to.

```text
drivers/<function>/<driver or chip family>/
  Cargo.toml
  driver.toml     its devices and what it may do
  src/
  SOURCES.md      the documents the driver was written from
```

Functions are `disk`, `input`, `net` and `usb` today. Others such as `graphics` and `audio` start with their first driver. Vendor and device ids are data and not folders, see [ADR 0005](../docs/adr/0005-folders-by-function.md).

## Add a driver

1. Look for a driver of the same chip family or class. Another id there is better than another driver.
2. Create the folder with a [`driver.toml`](#drivertoml). The build, the checks and the manager find the driver by this file.
3. Keep everything that needs no hardware in the library, so that it can be tested on any PC. [`net/virtio`](net/virtio) is a small example.
4. Test in QEMU if it can emulate the device, then on a real PC.

## Rules for drivers written with an AI

- **Specification first.** Write down how the device works and check it against a second source before writing code. In [one well documented case](https://vladimir.varank.in/notes/2026/02/freebsd-brcmfmac/), translating an existing driver directly failed and this way worked.
- **Every constant for a register has a source** in `SOURCES.md`. If there is none, treat it as a guess of the AI.
- **No code from Linux** in the prompt or in the driver, unless its license allows it. Most of Linux is GPL-2.0-only, which is [not compatible](https://www.gnu.org/licenses/license-list.html) with the GPL-3.0 of EvolOS. Prefer data sheets and code under a permissive license, and name them.
- **Never write to permanent memory, firmware, voltages or clocks** of a device unless a person has approved exactly this. It can destroy the hardware.
- **"Tested" means tested on the real device,** with its id and a report from a person. Compiling and QEMU do not count, except for devices that exist only in virtual machines.

## `driver.toml`

```toml
name = "usb"                            # of the cell and of the program
memory_mib = 16                         # the most it can use
rights = ["device", "device-memory"]    # device-memory for devices that read and write memory
provides = ["input", "blocks"]          # input, frames, blocks or serial

[[match]]
bus = "pci"
class = "0c0330"                        # or vendor and device
status = "tested"                       # tested, reported or untested
```

`bus` is `pci`, `virtio` with an `id`, or `platform` for fixed devices such as PS/2. If several drivers match a device, the most exact match wins. If two are equally exact, the check fails. New buses and services need a change in the [manager](../services/manager/build.rs).
