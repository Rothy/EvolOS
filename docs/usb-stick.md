# Start EvolOS from a USB stick

Version 0.1 is a preview: it starts, shows the detected hardware and accepts commands at the `ai>` prompt. There is no language model, installer or networking yet. EvolOS does not write to your disks.

## What you need

- A PC or Intel Mac with 64-bit UEFI (not legacy BIOS only, not ARM)
- A USB stick; **formatting deletes everything on it**

## Prepare the stick (Windows)

1. Build EvolOS: `python tools\build.py`
2. Plug in the stick and check its drive letter carefully.
3. In File Explorer, right-click the stick → **Format** → file system **FAT32** → **Start**.
   If FAT32 is not offered, use a stick of 32 GB or less.
4. Copy the `EFI` folder from `dist` to the stick.

The stick must then contain exactly this path:

```text
EFI\BOOT\BOOTX64.EFI
```

You do not need a tool such as Rufus.

## Start the PC from it

1. **Check BitLocker:** If the Windows disk is encrypted, have the recovery key ready before you change any BIOS settings.
2. Restart the PC and open the boot menu, usually with `F12`, `F11`, `F8`, `F9` or `Esc`, depending on the manufacturer. On a Mac, hold the `Option` key.
3. Temporarily turn off **Secure Boot** in the BIOS, because EvolOS is not signed. Turn it back on afterwards.
4. Select the entry with **UEFI** and the name of the stick.

Type `shutdown` to turn off the PC. Without the stick, it starts as usual again.

## If it does not work

| Problem | Possible cause |
|---|---|
| The stick is missing from the boot menu | Not FAT32, wrong path, or only legacy mode is active |
| A message about security or signatures | Secure Boot is still on |
| The keyboard does not respond | Try another USB port or a wired keyboard; Bluetooth does not work |
| Some keys produce the wrong character | The firmware usually uses the US keyboard layout |

## Test without a stick

With QEMU installed: `python tests\qemu\boot_test.py`
