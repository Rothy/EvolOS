# Start EvolOS from a USB stick

Version 0.2 starts into a chat with a language model that runs on your PC. Nothing is written to the disks in your PC unless you [install EvolOS](#install-evolos-on-a-disk) on one. EvolOS keeps your settings and the models you load on the stick, and the conversation ends when you switch off.

## What you need

- A PC or Intel Mac with 64-bit UEFI (not legacy BIOS only, not ARM) and 4 GB of memory. With 2 GB, choose the [smallest model](../services/model/README.md#tested-models) in Setup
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
EVOLOS\KERNEL.EFI
EVOLOS\MANAGER.ELF
EVOLOS\MODEL.GGU
```

You do not need a tool such as Rufus. At the first start, EvolOS adds the folder `EVOLOS\SAVED` for your settings, views and models. For a new version, copy both folders again and they stay. A build with a key for updates also loads new versions itself, see [ADR 0049](adr/0049-updates.md). Always eject the stick in Windows, because EvolOS stores no models on a stick that was pulled out while in use. If the power fails while a model is loading, some room on the stick can stay lost, and a file system check in Windows or another system gives it back. If the stick still has the older `EVOLOS\MODEL.NRM`, delete it, because it is no longer needed.

## Start the PC from it

1. **Check BitLocker:** If the Windows disk is encrypted, have the recovery key ready before you change any BIOS settings.
2. Plug the stick directly into the PC, not into a hub, a dock or a monitor. Restart the PC and open the boot menu, usually with `F12`, `F11`, `F8`, `F9` or `Esc`, depending on the manufacturer. On a Mac, hold the `Option` key.
3. Temporarily turn off **Secure Boot** in the BIOS, because EvolOS is not signed. Turn it back on afterwards.
4. Select the entry with **UEFI** and the name of the stick.

At the first start, EvolOS Setup opens. Nothing in it is required, and **Start using EvolOS** leads to the chat. You can open it again at any time with the gear at the top right. Loading the model can take a minute on a slow stick.

To turn off the PC, type `shut down`, or open Setup and select **Power**. Without the stick, it starts as usual again.

## Use a model in the cloud

Models from Mistral and Microsoft Foundry can answer in EvolOS with your own key. It stays encrypted on the stick, in a file of the free password manager [KeePassXC](https://keepassxc.org):

1. On your PC, create a new database in KeePassXC. Keep the format **KDBX 4** and choose a long passphrase. Add no key file and no hardware key.
2. Add an entry for each provider:

   | Field | Mistral | Microsoft Foundry |
   |---|---|---|
   | **Username** | The models, such as `mistral-5-nano, mistral-5-flash` | The name of your project |
   | **Password** | Your API key | The key of your project |
   | **URL** | `https://api.mistral.ai` | The endpoint of your project, such as `https://my-resource.services.ai.azure.com/api/projects/my-project` |

3. Save the database on the stick as `EVOLOS\keys.kdbx`.
4. Start EvolOS and enter the passphrase. Then open Setup with the gear at the top right, select **Language model** and choose a model.

EvolOS asks your Foundry project which models it has, and shows those that can chat. After you deploy another one, **Look again** finds it. To offer only certain models, use the address without a project, such as `https://my-resource.services.ai.azure.com`, and write the names of their deployments as the user name. Claude in Foundry is run by Anthropic, so Anthropic gets what you write to it.

EvolOS asks for the passphrase at each start, before anything else. Check the layout of the keyboard below the field, and click it to change it. If you forgot the passphrase, select **Continue without your keys**: everything works except the models in the cloud and Wi-Fi networks whose password is only in this file. You can still open the keys later in Setup. The passphrase protects only this file, not your PC. The chat always shows when a model in the cloud answers, and the provider may charge you for it, so set a spending limit there. Use a file of its own for EvolOS instead of the one with all your passwords.

EvolOS also saves your Wi-Fi passwords in this file. Type the password once in Setup under **Network**. If you have no file yet, EvolOS makes one: choose a passphrase there and select **Save the password**. Nothing else in the file changes, and KeePassXC opens it as before. The file from before the last change stays beside it as `keys-old.kdbx`. If you lose or damage `keys.kdbx`, rename that one.

## See your hardware

Open Setup and select **Hardware**, or type `show hardware`. EvolOS lists your devices, which of them have no driver yet, and your disks with their partitions. As soon as Setup says so, the same list is on the stick:

```text
EVOLOS\SAVED\HARDWARE.TXT
```

Attach this file to an issue, and it helps us choose the next drivers. It contains no serial numbers and no names you gave.

## Install EvolOS on a disk

EvolOS can also start from an NVMe disk inside your PC. **This erases the whole disk with everything on it, also Windows.** It works on a real PC, but few disks have been tried so far, so use a PC without files that you need.

1. Open Setup and select **Runs from**, or type `install evolos`. The list shows every disk with its size and what is on it.
2. Select **Install** next to the disk. It needs at least 32 GB. Setup says why if a disk does not fit.
3. Read the question. **Erase and install** starts, and Enter alone cancels.
4. When Setup says that EvolOS is installed, take out the stick and restart. If something else starts, choose the disk in the boot menu. Secure Boot has to stay off.

Settings, views, drivers and models are copied and from then on saved on the disk, also `keys.kdbx`. To bring or replace this file later, plug in a stick that has it, open Setup, select **Language model** and then **Copy the keys**. The stick stays as it is and still starts EvolOS. If the power fails during the installation, start from the stick and install again.

## If it does not work

| Problem | Possible cause |
|---|---|
| The stick is missing from the boot menu | Not FAT32, wrong path, or only legacy mode is active |
| A message about security or signatures | Secure Boot is still on |
| The keyboard does not respond | Try another USB port or a wired keyboard; Bluetooth does not work |
| EvolOS does not find the keys | The file must be `EVOLOS\keys.kdbx`, not in a folder below. Restart EvolOS after you copied it. If EvolOS runs from a disk, plug in a stick with the file |
| Some keys produce the wrong character | Open Setup with the gear at the top right and select **Keyboard**, or type `switch keyboard to German` |
| Nothing reacts any more, not even the mouse pointer | Wait for two minutes. EvolOS notices a chat that hangs and starts it again. If that does not help, switch the PC off and on, and please open an issue |
| Text on a black screen and nothing else | Please open an issue with a photo of it |

## Test without a stick

See [Test EvolOS locally](testing.md).
