# Test EvolOS locally

You do not need a second PC. EvolOS boots in QEMU, a virtual machine, from a virtual USB stick. Real PCs are only needed for what a virtual machine cannot show.

| Level | When | How |
|---|---|---|
| Automated boot test | After every change | `python tests/qemu/boot_test.py` |
| Virtual machine by hand | When the screen or keyboard input changes | [Command below](#use-it-by-hand) |
| Real PC | After larger steps, and for firmware, USB, graphics or network changes | [USB stick guide](usb-stick.md) |

## What you need

- [Rust](https://rustup.rs) with the target `x86_64-unknown-uefi`
- Python 3
- QEMU with UEFI firmware. The Windows version already includes it. On Debian and Ubuntu, install `qemu-system-x86` and `ovmf`.

The test finds QEMU on the `PATH` or in `C:\Program Files\qemu`. For any other location, set the environment variable `QEMU` to the full path of `qemu-system-x86_64`.

## What the boot test does

1. It builds EvolOS into `dist`.
2. It starts QEMU without a window and presents `dist` as a USB stick.
3. It reads the screen text and types through the serial port.
4. It waits for the start message and the `ai>` prompt, then checks `info`, a typo corrected with backspace, a sentence that is not a command, and `shutdown`.

It ends with `OK` or with `ERROR` and the last output of EvolOS. A crash or a missing reply counts as an error. GitHub runs the same test for every push and pull request.

When you add or change a command, extend `run()` in [boot_test.py](../tests/qemu/boot_test.py).

## Use it by hand

Run this in PowerShell from the root of the repository:

```powershell
python tools\build.py
& "C:\Program Files\qemu\qemu-system-x86_64.exe" -machine q35 -m 512 `
  -drive "if=pflash,format=raw,readonly=on,file=C:\Program Files\qemu\share\edk2-x86_64-code.fd" `
  -drive "if=none,id=stick,format=raw,file=fat:rw:dist" `
  -device qemu-xhci -device "usb-storage,drive=stick,bootindex=0" `
  -monitor stdio
```

A window opens in which you can type. The terminal shows the QEMU monitor, which is also useful for scripts and coding agents:

| Monitor command | Effect |
|---|---|
| `sendkey h` | Presses a key, `sendkey ret` presses Enter |
| `screendump temp/screen.ppm` | Saves a screenshot; the folder must exist, and Git ignores `temp` |
| `quit` | Ends the virtual machine |

On Linux, use the firmware paths listed in `FIRMWARE` in [boot_test.py](../tests/qemu/boot_test.py).

## What only a real PC shows

- Differences between firmware vendors, and Secure Boot
- Real USB controllers and keyboards
- Screen resolution and graphics
- Real network cards

A green boot test therefore does not prove that EvolOS runs on a particular PC. [Hardware reports](../CONTRIBUTING.md#ideas-and-questions) are welcome. Photos from a phone can contain your location, so remove it before you publish them.
