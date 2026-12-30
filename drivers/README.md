# Drivers

Each driver is a program in its own cell. It reaches only its device and the cells it is connected to.

```text
drivers/<function>/<driver or chip family>/
  Cargo.toml
  driver.toml     its devices and what it may do
  src/
  program.js      the same driver as a program, if there is one
  SOURCES.md      the documents the driver was written from
  REPORT.md       what a person saw who tried it, if it was shared from EvolOS
```

Functions are `audio`, `disk`, `input`, `net` and `usb` today. Drivers from the workshop are in `usb` or `pci`, by the bus of their device. Others such as `graphics` start with their first driver. Vendor and device ids are data and not folders, see [ADR 0005](../docs/adr/0005-folders-by-function.md).

## Add a driver

1. Look for a driver of the same chip family or class. Another id there is better than another driver.
2. Create the folder with a [`driver.toml`](#drivertoml). The build, the checks and the manager find the driver by this file. In `usb`, a driver in Rust also needs its line in the [`Cargo.toml`](../Cargo.toml) of EvolOS, because folders there can be without a crate. A folder without a `driver.toml` is no driver. It is a library that several drivers share, such as [`net/intel-wifi`](net/intel-wifi).
3. Keep everything that needs no hardware in the library, so that it can be tested on any PC. [`net/virtio`](net/virtio) is a small example.
4. Test in QEMU if it can emulate the device, then on a real PC.

**A camera that does not follow the standard** needs no driver of its own in Rust. [`usb/camera/src/model.rs`](usb/camera/src/model.rs) has the few functions in which cameras differ, and the place for its numbers. A program can [do the same](#a-camera).

## Rules for drivers written with an AI

- **Specification first.** Write down how the device works and check it against a second source before writing code. In [one well documented case](https://vladimir.varank.in/notes/2026/02/freebsd-brcmfmac/), translating an existing driver directly failed and this way worked.
- **Every constant for a register has a source** in `SOURCES.md`. If there is none, treat it as a guess of the AI.
- **No code from Linux** in the prompt or in the driver, unless its license allows it. Most of Linux is GPL-2.0-only, which is [not compatible](https://www.gnu.org/licenses/license-list.html) with the GPL-3.0 of EvolOS. Prefer data sheets and code under a permissive license, and name them.
- **Never write to permanent memory, firmware, voltages or clocks** of a device unless a person has approved exactly this. It can destroy the hardware.
- **"Tested" means tested on the real device,** with its id and a report from a person. Compiling and QEMU do not count, except for devices that exist only in virtual machines.

## A driver as a program

A driver can also be a program in the [language of processes](../sdk/script/README.md), which EvolOS runs without compiling it ([ADR 0033](../docs/adr/0033-drivers-built-on-evolos.md)). Each one gets a [cell of its own](../services/driver). The example is [`program.js`](input/ps2/program.js) for PS/2. It does the same as the driver in Rust and runs only if `PS2.ELF` is not on the stick.

A program has two functions, unless it is for [a camera](#a-camera):

- `start()` prepares the device. It returns `false` if there is none.
- `round()` looks at the device once. The cell calls it about every 5 milliseconds, because cells cannot wait for interrupts yet.

It can use only what its `driver.toml` names. The rest is missing in its cell, and the kernel would refuse it as well.

| Name | Functions | Needs |
|---|---|---|
| `time` | `now()` and `wait(milliseconds)` | |
| `log` | `write(text)` | |
| `ports` | `read(port)` and `write(port, value)` with `"data"` or `"command"` | `device` and PS/2 |
| `registers` | `read8(place)`, `write8(place, value)`, the same with `16` and `32` | `device` on PCI, for drivers from the [workshop](../docs/adr/0065-own-drivers-for-pci-devices.md) or the [signed list](../docs/adr/0075-listed-drivers-for-pci.md) |
| `memory` | `take(bytes)` returns an address for the device. `read8(address)`, `write8(address, value)`, the same with `16` and `32` | `device-memory` |
| `usb` | `endpoints()`, `control(kind, request, value, index, data or length)`, `read(endpoint, length, milliseconds)` and `write(endpoint, bytes)` | a USB device, for drivers from the [workshop](../docs/adr/0035-workshop-for-drivers.md) or the [signed list](../docs/adr/0054-drivers-from-a-signed-list.md) |
| `camera` | `modes(list)`, see [below](#a-camera) | a USB device, for drivers from the [workshop](../docs/adr/0067-own-drivers-for-cameras.md) or the [signed list](../docs/adr/0054-drivers-from-a-signed-list.md) |
| `network` | `card(address, hasCable)`, `receive(address, length)` hands over a frame in `memory`, and `next(address)` writes the next one to send there and returns its length, or 0 | a network card on PCI, for drivers from the [workshop](../docs/adr/0065-own-drivers-for-pci-devices.md#a-network-card-serves-the-network) or the [signed list](../docs/adr/0075-listed-drivers-for-pci.md) |
| `input` | `devices(keyboard, mouse)`, `key(usage, pressed)`, `move(x, y)`, `position(x, y)`, `button(number, pressed)`, `wheel(steps)` | `input` in `provides` |

With `usb`, a program reaches exactly one device, which no other part of EvolOS uses. `endpoints()` lists its endpoints with `address`, `kind`, `size` and `interface`. Bytes are lists of numbers. For a kind from 0x80 on, `control` takes a length and returns the bytes of the device. Otherwise it takes the bytes for the device and returns whether the device took them. `read` returns `null` if nothing came in time, and the next call goes on waiting for the same transfer.

**Limits:** `start()` has 10 seconds and 5 million steps, `round()` 1 second, 200,000 steps and 128 messages. A transfer with `usb` has up to 4096 bytes, or 512 bytes for a request to the device. A program is at most 64 KiB long, or 60 KiB in the signed list, and can take 1 MiB of memory for its device. If it breaks a rule or a limit, its cell ends, the log names the function and the line, and the manager starts it again after a pause. A program cannot catch this with `try`.

**Devices on PCI:** EvolOS lends one only to a driver that a person built or loaded from the signed list, and [not every kind](../docs/adr/0069-drivers-for-pci-without-vt-d.md#decision). With VT-d, the device [reaches only the memory of its program](../docs/adr/0060-devices-reach-only-their-memory.md). Without it, a wrong address makes the device overwrite any memory, so give it only addresses from `memory.take`. The build refuses all other programs for PCI. The program cannot write the configuration of the device.

**Not yet:** The service `blocks` is missing, and `frames` exists only as `network`. Of a USB device, only the first setting of each interface can be used, and only endpoints of the kinds bulk and interrupt, except for the pictures of a camera. Only a driver in Rust can [receive another stream](../docs/adr/0063-cameras.md), such as sound.

**Locked:** For PS/2, the cell knows all commands of the controller and lets only those for keyboard and mouse through. For USB, the cell of the controller lets standard requests only read, and it lets nothing through to the interface for new firmware (class FE, subclass 01). For PCI, VT-d lets the device reach only the memory of its program, if the PC has it and it is on. No lock can know which registers of a device, which requests that a manufacturer invented, or which commands to a keyboard or mouse, change something for good. There, only the rules above and the person who reads the program protect the hardware.

### A camera

A program for a USB camera sends its requests and describes its packets. EvolOS receives the packets, makes the pictures and shows them ([ADR 0067](../docs/adr/0067-own-drivers-for-cameras.md)). It calls `camera.modes(list)` in `start()` and has these functions. `round()` can be missing.

- `begin(mode)` prepares the camera and returns where the packets come from and how they form a picture, or `false`.
- `go(mode)` starts a camera that wants to be started only when its packets can arrive. It can be missing.
- `end()` switches the camera off.

What a model gets explains everything else: the [rules](../services/workshop/src/camera.md) and an [example](../services/workshop/src/camera.js). If the program is wrong, the log says which packets came and how they begin.

## A driver shared from EvolOS

A driver from the [workshop](../docs/adr/0035-workshop-for-drivers.md) can become a pull request in the name of the person who built it ([ADR 0038](../docs/adr/0038-shared-drivers.md)). Its folder in `usb` or `pci` has only `driver.toml`, `program.js`, `SOURCES.md` and `REPORT.md`. A [workflow](../.github/workflows/shared.yml) checks these files without running the program. The model may have worked [from what it knows](../docs/adr/0062-reviewer-for-drivers.md), and `SOURCES.md` says so. The other rules above apply as well, and the maintainer who merges it answers for them.

**If EvolOS already drives the device, also by its class, the work still counts.** The maintainer merges the pull request, so the person stays its author. In the same push, they take what is useful into the driver that is there, such as a number, a special case or the report about a real device, and remove the rest. Two drivers for one device do not stay.

After the merge, the maintainer puts the driver into the [signed list of drivers](../docs/release.md#drivers). Whoever has the device can then load it in EvolOS, without a new version ([ADR 0054](../docs/adr/0054-drivers-from-a-signed-list.md)). The list cannot have a driver for several devices, because the report of a person names only one.

## `driver.toml`

```toml
name = "usb"                            # of the cell and of the program
memory_mib = 16                         # the most it can use
rights = ["device", "device-memory"]    # device-memory for devices that read and write memory
provides = ["input", "blocks"]          # input, frames, blocks, serial, radio or speakers

[[match]]
bus = "pci"
class = "0c0330"                        # or vendor and device
status = "tested"                       # tested, reported or untested
```

`bus` is `pci`, `virtio` with an `id`, or `platform` for fixed devices such as PS/2. Shared drivers have `usb` or `pci` with `vendor` and `device`. `radio` is for Wi-Fi: the cell [`wifi`](../services/wifi) tells the driver which network to join. If several drivers match a device, the most exact match wins. If two are equally exact, the check fails. New buses and services need a change in the [manager](../services/manager/build.rs).

Some devices need a program of their maker, which they lose with the power. `files = ["IWXCC.FW"]` names the files on the stick that the cell can read. [`firmware.py`](../tools/firmware.py) loads them for the build, packs them with gzip and is the place for a new one. The driver unpacks the one that its device needs, as [`intel-wifi`](net/intel-wifi/src/packed.rs) does. Its license has to allow passing the file on, see [ADR 0066](../docs/adr/0066-wi-fi.md).

A shared driver can also have these two lines before `[[match]]`, which count as 1 if they are missing:

```toml
version = 2                             # higher with each change of the program
interface = 1                           # what the program needs of EvolOS
```

EvolOS offers a higher version to everybody who has a lower one for the same device, and goes back to that one if the new version ends in its first ten seconds.

Interface 1 is everything in the table of [functions](#a-driver-as-a-program) except `camera`, which needs interface 2. An EvolOS that offers less than a driver needs does not load it.
