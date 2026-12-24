# Start EvolOS from a USB stick

Version 0.2 starts into a chat with a language model that runs on your PC. Nothing is written to the disks in your PC. EvolOS keeps your settings and the models you load on the stick, and the conversation ends when you switch off.

## What you need

- A PC or Intel Mac with 64-bit UEFI (not legacy BIOS only, not ARM) and 4 GB of memory
- A keyboard. A mouse helps but is not needed
- A USB stick; **formatting deletes everything on it**

## Prepare the stick (Windows)

1. Get the language model once, then build EvolOS. [Test EvolOS locally](testing.md#what-you-need) lists what you need.

   ```text
   python tools\model.py
   python tools\build.py
   ```

2. Plug in the stick and check its drive letter carefully.
3. In File Explorer, right-click the stick → **Format** → file system **FAT32** → **Start**.
   If FAT32 is not offered, use a stick of 32 GB or less.
4. Copy the folders `EFI` and `EVOLOS` from `dist` to the stick.

The stick must then contain these paths, among others:

```text
EFI\BOOT\BOOTX64.EFI
EVOLOS\MANAGER.ELF
EVOLOS\MODEL.NRM
```

You do not need a tool such as Rufus. At the first start, EvolOS adds the folder `EVOLOS\SAVED` for your settings and models. For a new version, copy both folders again and they stay. Always eject the stick in Windows, because EvolOS stores no models on a stick that was pulled out while in use.

## Start the PC from it

1. **Check BitLocker:** If the Windows disk is encrypted, have the recovery key ready before you change any BIOS settings.
2. Plug the stick directly into the PC, not into a hub, a dock or a monitor. Restart the PC and open the boot menu, usually with `F12`, `F11`, `F8`, `F9` or `Esc`, depending on the manufacturer. On a Mac, hold the `Option` key.
3. Temporarily turn off **Secure Boot** in the BIOS, because EvolOS is not signed. Turn it back on afterwards.
4. Select the entry with **UEFI** and the name of the stick.

Loading the model can take a minute on a slow stick. Select **Shut down** at the top right, or type `shut down`, to turn off the PC. Without the stick, it starts as usual again.

## See your hardware

Type `show hardware`. EvolOS lists your devices, which of them have no driver yet, and your disks with their partitions. As soon as the view says so, the same list is on the stick:

```text
EVOLOS\SAVED\HARDWARE.TXT
```

Attach this file to an issue, and it helps us choose the next drivers. It contains no serial numbers and no names you gave.

## If it does not work

| Problem | Possible cause |
|---|---|
| The stick is missing from the boot menu | Not FAT32, wrong path, or only legacy mode is active |
| A message about security or signatures | Secure Boot is still on |
| The keyboard does not respond | Try another USB port or a wired keyboard; Bluetooth does not work |
| Some keys produce the wrong character | Select **Keyboard** at the top right, or type `switch keyboard to German` |
| Text on a black screen and nothing else | Please open an issue with a photo of it |

## Test without a stick

See [Test EvolOS locally](testing.md).
