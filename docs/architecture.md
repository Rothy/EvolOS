# How EvolOS works today

This page describes what exists. Where we want to go is in the [plan](plan.md), and why we chose this way is in the [decisions](adr/). The folder [`architecture/`](architecture/) holds proposals that are not approved.

## Parts

```text
                    manager         starts all cells, hands out rights
                       |
    ps2 ----+          |
            +---- display ---- chat -------------- picker ---- model
    usb ----+                  | | | | |             |
       |                       | | | | +- sharing    |
       |                       | | | |      |        |
       |                       | | | +---- fetcher   |
       |                       | | |        |  |     |
       |                       | | +-- library |     |
       |                       | |        |    |     |
       +------- storage -------+-|--------+    |     |
                   |             |             |     |
                 nvme            +-- clock ----+     |
                                 |    |        |     |
    virtnet ---- network --------+----+--------+-----+
     or e1000e
     or igc
     or iwx ---- wifi

    chat, picker, storage, fetcher ---- keys
    chat, keys ------------------------ wifi
    chat, storage, network, usb ------- devices
    chat, devices --------------------- automate
    chat, storage, fetcher, driver ---- workshop
    chat, storage --------------------- analysis
    chat, fetcher, manager ------------ updates
    chat, network, clock -------------- web
    chat, hda ------------------------- sound
    chat ------------------------------ page, one for each open web page
    usb -- driver, only during a try
    usb -- camera -- viewer -- chat, only while a person looks
  ------------------------------------------------
                     kernel         separates the cells, passes messages
```

| Part | Task | Rights |
|---|---|---|
| [`start`](../start) | The first program. Chooses [which version of EvolOS starts](adr/0049-updates.md) and does nothing else | Runs before the kernel |
| [`boot`](../boot) | Loads everything from the stick or the disk through the firmware, then takes over the PC. Contains the code for the x86-64 processor | Kernel |
| [`kernel`](../kernel) | Memory, threads, channels and rights. Knows no hardware and also runs in tests on your PC | Kernel |
| [`manager`](../services/manager) | Starts the other cells, connects them, starts them again when they crash and lists the hardware | All that the kernel can give |
| [`display`](../services/display) | Draws the window and the mouse pointer, turns input into keys and clicks | Screen |
| [`ps2`](../drivers/input/ps2) | Driver for old keyboards and most built-in ones | Keyboard ports |
| [`driver`](../services/driver) | Runs a [driver that is a program](../drivers/README.md#a-driver-as-a-program), one cell for each. Today that is `ps2`, if its own file is missing on the stick, `trial` for the driver that a person tries in the workshop, and `driver 1` to `driver 4` for those that [they keep](adr/0037-drivers-that-stay.md). Also shows the picture if that is [the driver of a camera](adr/0067-own-drivers-for-cameras.md) | Those of the driver. The last five have none and get one device on loan, a USB device or a [PCI device](adr/0069-drivers-for-pci-without-vt-d.md) |
| [`workshop`](../services/workshop) | Leads a person from a USB or PCI device without a driver to a program for it: holds what the model read, the description, the program, the reviews and the log of each try. The person says yes once. A model gets its questions through the chat, and nothing starts before a [reviewer](adr/0062-reviewer-for-drivers.md) agrees. See [ADR 0035](adr/0035-workshop-for-drivers.md) | None |
| [`analysis`](../services/analysis) | Leads a person from an old device to a second life for it: makes photos small and removes everything else from the file, and holds the notes of the model. A model that can see and search gets its questions through the chat. It says what a [helper](adr/0071-one-helper-for-old-devices.md) at USB is to measure. See [ADR 0068](adr/0068-upcycling.md) | None |
| [`updates`](../services/updates) | Asks GitHub for a new version of EvolOS and loads the files that changed. It decides nothing: the manager checks the signature and every file. See [ADR 0049](adr/0049-updates.md). It loads [drivers from the signed list](adr/0054-drivers-from-a-signed-list.md) the same way | Hand over new versions |
| [`usb`](../drivers/usb/xhci) | Driver for USB keyboards, mice, hubs, sticks, disks and serial ports | USB controllers, device memory |
| [`camera`](../drivers/usb/camera) | Driver for USB cameras of the standard class. Starts when a person opens the camera and ends when they leave it: [ADR 0063](adr/0063-cameras.md) | None of its own, gets one camera on loan |
| [`nvme`](../drivers/disk/nvme) | Driver for NVMe disks, which most newer SSDs are. It writes only to a disk that the manager opened | NVMe controllers, device memory |
| [`hda`](../drivers/audio/hda) | Driver for sound that is built into the PC. It plays what `sound` mixed, looks at the device about every five milliseconds, and counts each time it had nothing to play | HD Audio controllers, device memory |
| [`virtnet`](../drivers/net/virtio) | Driver for the network card of a virtual machine | This card, device memory |
| [`e1000e`](../drivers/net/e1000e) | Driver for network cards of Intel, such as the I219 on many mainboards | This card, device memory |
| [`igc`](../drivers/net/igc) | Driver for the network cards I225 and I226 of Intel with 2.5 gigabits | This card, device memory |
| [`iwx`](../drivers/net/iwx) | Driver for Wi-Fi cards of Intel, from the AX200 to the AX211. Loads the program of Intel into the card, listens on the channels, and is one more network card for `network` | This card, device memory, read the programs for it |
| [`wifi`](../services/wifi) | Reads what is on the air, joins the network that a person chose, and proves the password. The driver gets only the keys of the connection. See [ADR 0066](adr/0066-wi-fi.md) | Get random numbers |
| [`network`](../services/network) | Gets an address for each card, finds out how far its way into the internet works and opens connections over the [best line](adr/0064-several-lines-at-once.md): for the picker to servers the user named or searched for, for `devices` to devices and other managers at home, each on one fixed port, for the fetcher to GitHub, Hugging Face, Mistral and Microsoft Foundry. It also carries packets between the clock and time servers. Only while there is a [unit](adr/0051-units.md) to announce, others at home can connect, on one port | See the list of network cards |
| [`fetcher`](../services/fetcher) | Gets files from GitHub and Hugging Face, encrypted with TLS 1.3, and passes them on piece by piece. It also sends to fixed places: for `sharing` to three at GitHub, for `keys` to the two providers of models, and for nobody else. The `clock` tells it the time in case that of the PC cannot be right | Know the date, get random numbers |
| `web` | The same program as `fetcher`, only for web pages. Reaches no server but the sites that the person agreed to | Know the date, get random numbers |
| [`made`](../views/made) | Shows one view that a model built and does what it says. Starts for each open view as `view 1` to `view 4`, gets the description and input from the chat and returns a picture and its text | None |
| [`page`](../views/page) | Shows one web page with the engine Blitz. Starts for each open page as `view 1` to `view 4`, gets files and input from the chat and returns a picture. See [ADR 0036](adr/0036-web-pages-as-views.md) | None |
| [`viewer`](../views/camera) | Shows the picture of the camera, in the place of a view. Reads the pictures from the memory of `camera` and stores nothing | None |
| [`sound`](../services/sound) | Mixes everything that plays, with the volume that a person chose. The sound is in shared memory, and messages only say how far it is. It hears everything, so it reaches nothing else. See [ADR 0074](adr/0074-sound.md) | None |
| [`clock`](../abilities/time) | Knows the time, first from the PC and then from time servers that agree. The chat shows it in the time zone the user chose, or else in UTC. The fetcher checks certificates with it if the clock of the PC cannot be right | Know the date |
| [`library`](../services/library) | Knows the [list of language models](../services/library/models.json), loads a model onto the stick and compares every byte with the list | None |
| [`sharing`](../services/sharing) | Signs the user in at GitHub with a code and sends the views, the drivers and what is known about [old devices](adr/0068-upcycling.md), if the user wants to share it. It keeps the key in memory until the PC is switched off | None |
| [`keys`](../services/keys) | Opens the user's file of keys with the passphrase and sends questions together with the right key to a model in the cloud. Tells nobody a key. Puts passwords of Wi-Fi networks into the file | Know the date, get random numbers |
| [`devices`](../services/devices) | Keeps the list of paired devices and checks what may be done with them. It keeps the key of this EvolOS and talks to the devices, encrypted, through `network`. See [ADR 0027](adr/0027-device-management.md). If a person wants it, this EvolOS and its devices are a [unit](adr/0051-units.md) with a name, and up to three others join it, keep a copy of the list and can take over. It also knows on which of them Automation runs, and carries its wishes there and back. It also finds out [what is plugged in over USB](adr/0032-devices-over-usb.md) and [pairs it](adr/0030-pairing.md). It [installs new firmware](adr/0055-firmware-from-evolos.md) on the devices, one after the other, and [introduces two devices](adr/0050-devices-talk-directly.md#how-evolos-introduces-them) to each other, so that one can use an output of the other. It makes a [helper for old devices](adr/0071-one-helper-for-old-devices.md) from a new board and reads what it measures | Get random numbers, read the firmware for the ESP32-C3 that belongs to this version |
| [`automate`](../services/automate) | Keeps [one list of things](adr/0056-automation-beside-devices.md#what-is-built): the outputs and contacts of all paired devices, with what is desired and what is measured. It never talks to a device. It asks `devices` to switch something, and `devices` checks the rights and asks the person. In a unit, it can [run on another EvolOS](adr/0056-automation-beside-devices.md#automation-on-another-evolos) than the one with the devices | None |
| [`storage`](../services/storage) | Keeps the settings, the views, the list of paired devices, what `automate` has to remember, loaded models and the list of the hardware on the stick or the disk from which EvolOS started, gives `keys` the locked file of keys, replaces it with a changed one, gives `devices` the firmware for microcontrollers, and finds the partitions of all disks | All disks, but NVMe only for reading. If EvolOS runs from an NVMe disk, that one also for writing |
| [`install`](../services/install) | Erases one disk and copies EvolOS to it. Starts only after a person agreed, and ends when it is done. See [ADR 0047](adr/0047-install-on-a-disk.md) | The disk that the person chose, and for reading what EvolOS started from |
| [`chat`](../views/chat) | The [views](../views/README.md) you see: conversation, overview of the cells, [menu of the views](adr/0034-views-that-stay.md), [EvolOS Setup](../views/setup), the [list of devices](../views/devices), the [list of things](../views/automation) that can be switched, the [workshop for drivers](../views/workshop), the [way to a second life for old devices](../views/analysis) and views that [a model builds](../views/made), made of [`elements`](../elements) | See and end cells, switch off |
| [`picker`](../services/picker) | Holds the conversation and gives each question to the first model that can be reached, on this PC, in the home network or in the cloud | None |
| [`model`](../services/model) | Runs the language model on the processor | Read the model file |

Which cell gets which rights is written in [`manifest.rs`](../services/manager/src/manifest.rs), and for a driver in its [`driver.toml`](../drivers/README.md#drivertoml). The overview in EvolOS shows the same list.

## Cells

A cell is a program with its own memory. It reaches everything else through **handles**: numbers that stand for a kernel object, such as a channel or a piece of memory, together with rights. A cell can pass a handle on with the same or fewer rights, never with more. There are no user names, no global paths and no way to ask for something by name. What a cell holds no handle for does not exist for it.

- The kernel calls are all in [`kernel-api`](../kernel-api/src/lib.rs). None of them knows files, keys or pictures.
- Messages between cells are Rust enums in [`protocol`](../sdk/protocol/src/lib.rs). A cell must expect any message, also a wrong one.
- How several EvolOS work together, with one active and the others ready to take over, is written once, in [`unit`](../sdk/unit/src/lib.rs): [ADR 0051](adr/0051-units.md).
- What a user or a model can change is one list in [`actions`](../sdk/actions/src/lib.rs), and fixed rules check every wish. The model looks for an order first and only then answers in words: [ADR 0013](adr/0013-one-list-of-actions.md).
- What the AI knows about EvolOS is in the [handbook](../sdk/handbook/README.md). A question brings the topics that fit it: [ADR 0023](adr/0023-handbook-for-the-ai.md).
- Only `devices` talks to devices. If `automate` wants to switch something that nobody called harmless, `devices` asks the person itself, through the chat. The chat shows this question only for what the person just switched in the list of things, and answers every other one with no: [ADR 0056](adr/0056-automation-beside-devices.md#what-is-built).
- If a cell crashes, the manager starts it again and waits longer each time, up to five minutes. After six crashes in a row the overview shows it as failed. Without the display or the chat nobody can use the PC, so then EvolOS stops with a message.
- The display and the chat can also hang, which is no crash. The manager asks both every five seconds whether they still work, and one that is silent for a minute starts again. This has [a count of its own](../services/manager/src/health.rs) that never stops the PC: if a cell hangs again after three such restarts within ten minutes, it stays as it is until the next start or the next version, and the rest goes on. If so many messages wait for one of them that one gets lost, that counts like silence. A cell that starts again keeps what it keeps after a crash. While the chat tries a view that a model wrote, it gives a sign before each step, because that can take minutes on a slow PC. The time in which the whole PC stood still does not count.
- If the firmware offers no picture, for example because no screen is connected, the display draws into ordinary memory of 1920 x 1080 instead. Nobody sees it, but everything else runs as usual. The log and the list of the hardware say so.
- The picker outlives a crash of the chat or the model, so the conversation comes back.
- Models on other computers are found, approved and ordered by the user: [ADR 0014](adr/0014-stronger-models-in-the-home-network.md).
- Models in the cloud answer with the user's own key. It is in a file of KeePassXC: [ADR 0025](adr/0025-models-in-the-cloud-and-keys.md). EvolOS changes only the passwords of Wi-Fi networks in it, and the file before stays beside it: [ADR 0070](adr/0070-keys-at-the-start.md).
- Whoever needs something from the internet asks the `fetcher`, with the messages in [`internet.rs`](../sdk/protocol/src/internet.rs). It alone knows TLS and HTTP, and the `network` decides which servers it reaches: [ADR 0017](adr/0017-drivers-from-the-internet.md).
- If the user writes the address of a web page and agrees to its site, the chat has the manager start a cell for it. The cell asks the chat for every file, and the chat lets `web` load only what is on an approved site. Four pages can be open at a time. If one crashes, only that view ends: [ADR 0036](adr/0036-web-pages-as-views.md).
- What the user sets, such as keyboard, time zone, address and chosen models, is saved where EvolOS started and survives a power cut: [ADR 0015](adr/0015-save-on-the-stick.md).
- A model counts only when all of it is on the stick, was read back and has the checksum from the list. Until then it has no entry in the settings, and what a power cut leaves behind is removed at the next start. The storage adds files of its own and never changes the file of somebody else: [ADR 0021](adr/0021-list-of-models.md).
- At the start, `boot` loads the model the user chose. If it is missing, does not fit into the memory or cannot be read, it loads the included one and the library says why. If the user chooses another model later, the manager starts only the `model` cell again, which gets the file from `storage`, one part after the other. If a chosen model cannot run, the included one takes over in the same way.
- Settings travel block by block, and each step waits until the stick has written the one before. Models travel in pieces of 64 KB through memory that `storage` shares with the USB driver.
- Disks inside the PC are only [read](adr/0016-read-disks-before-writing.md), with two exceptions: the one that a person chose in Setup for the installation, and the one from which EvolOS started. The driver refuses to write to all others: [ADR 0047](adr/0047-install-on-a-disk.md).
- The manager lists all devices on the PCI bus with the cell that drives them, the USB driver adds what is plugged in, and `storage` adds the disks with their partitions. Setup shows this list, and the stick has it as a file.
- If the user wants to have something to use, the model describes a view in data. On this PC, only what can become a valid description leaves the model. The chat checks every description as a whole and has the manager start a cell for it, which calculates and draws it. The cell has no rights, and if it crashes, only that view ends: [ADR 0020](adr/0020-views-by-the-model.md), [ADR 0036](adr/0036-web-pages-as-views.md).
- A model on another computer writes the view in [parts](../sdk/parts/README.md): the view, elements, processes and the names of abilities. The processes are functions that run in our own [interpreter](../sdk/script/README.md), with limits and without a way to files, devices or the network. The chat tries such a view before it opens it and sends mistakes back to the model, at most twice: [ADR 0026](adr/0026-views-in-parts.md).
- Below every view is a line to the model. With a question there, the model reads the text that the view shows, but no password. A large model can also use and change a view that a model built. The chat hands each step to the cell of the view, by the names of the elements: [ADR 0039](adr/0039-a-line-in-every-view.md).
- A view that the model built can be shared with everybody. EvolOS asks when the user leaves it, and the user chooses the parts. `sharing` sends them as an issue in the name of the user, and a [workflow](../.github/workflows/shared.yml) checks them and makes a pull request of them: [ADR 0024](adr/0024-sharing.md). A [driver](adr/0038-shared-drivers.md) that works goes the same way, and the user can read each of its files first. Others load it from a [signed list](adr/0054-drivers-from-a-signed-list.md): `updates` fetches it, the manager checks it, and after a yes the chat keeps it like a driver of their own.
- The model on this PC ends an answer after 1024 tokens, or when it has used half of the free room, so there is room for more questions. The description of a view may take 1500, because it does not stay in the conversation.
- The USB driver starts a device, a hub or a whole controller again when it makes trouble. After six times in a row it ignores the device until you plug it in again.

[`probe`](../tests/probe) is a cell that tries to break out. It is part of the [checks](testing.md). [`intruder`](../tests/intruder) is one that takes the place of `automate` and lies to its neighbors. The boot test starts it. [`stuck`](../tests/stuck) takes the place of the chat there and hangs, and [`flood`](../tests/flood) does it too and reads nothing.

## Known limits

EvolOS is a prototype. Please do not protect real data with it.

- **Drivers for USB, disks and network:** Devices write into memory on their own. On a PC with Intel VT-d, a device reaches only the memory of its driver, see [ADR 0060](adr/0060-devices-reach-only-their-memory.md). This was tried only in QEMU. Without VT-d, with VT-d off in the firmware, or on a PC with a processor from AMD, such a driver could reach all memory if it was taken over. The same is true for a [driver that a person built for a PCI device](adr/0069-drivers-for-pci-without-vt-d.md). The list of the hardware says which it is.
- **Network:** Cables and Wi-Fi. Several cards work [at the same time](adr/0064-several-lines-at-once.md), and nothing is passed on from one to another. For Wi-Fi there is one driver, for Intel cards from the AX200 to the AX211, and nobody has tried it on a real PC yet. EvolOS joins only networks with WPA2 or WPA3 and a password, and open ones after a clear yes. Everything else about Wi-Fi is in [ADR 0066](adr/0066-wi-fi.md). EvolOS uses IPv4, and IPv6 only for its devices inside the own network. For cables there are drivers for Intel cards and for virtual machines. Connections to models at home go only to private addresses and are not encrypted, those to the cloud always are. In the internet, EvolOS opens a connection to `example.com` to see whether the way is free, without sending anything, asks [four time servers](../abilities/time/README.md#time-servers) for the time, and reaches GitHub when the user checks the network. For the first wish for a view, it also fetches the newest [catalog](../views/catalog/README.md) from there, without telling the wish. The library asks GitHub for a newer list and Hugging Face for a model only on request. For a new version of EvolOS, it asks GitHub when the user wants it, once a day if they chose automatic updates, and never if they turned updates off. It loads the list of drivers when the user looks for one, and with automatic updates also when they open the devices and one of them has no driver. The workshop for drivers loads source code of FreeBSD from there after the user agreed to the names of the files. If the user shares a view, EvolOS signs in at `github.com` and sends the view to `api.github.com`. If the user opens a web page, EvolOS loads it and its files from the sites the user agreed to, and sends what the user enters into a form there. Cookies go along only if the user allowed them for this page. The same holds for what its scripts request. If the user chose a model in the cloud, the conversation goes to its provider. [ADR 0008](adr/0008-network-explains-itself.md) explains the choices.
- **Cells that hang** are noticed only if they are the display or the chat. Any other cell that hangs stays until a person restarts it, or until too many messages of the manager wait for it. A driver that keeps all processors busy for a minute could make the chat look as if it hung.
- **Taking rights back** is only possible by ending the cell.
- **Processor flaws** such as Spectre are not handled, apart from separate page tables for each cell. Addresses are not random.
- **Memory:** A cell cannot give back a mapping, and it can hold 256 in its life. Page tables do not count against its limit. Without VT-d, memory for devices stays reserved after a crash of a driver.
- **Sound:** Only sound that is built into the PC, and only playing. All sockets and the speakers play the same, about 80 milliseconds after it was mixed. USB headsets, Bluetooth, the sound of a screen and microphones are missing. Until now, only the melody in Setup plays.
- **USB:** Hubs up to five levels deep. Devices with USB 3 speeds, such as many sticks, only directly at the PC. Disks up to 2 TB with blocks of 512 bytes. The driver asks the controller regularly instead of waiting for an interrupt. Serial ports work with the USB standard for them and with the chips CP210x, FTDI and CH340. So far, the driver was tried only with an FTDI chip that QEMU emulates. Cameras show a picture and no sound, one at a time, and no real one was tried yet.
- **Drivers from the workshop and the signed list** cannot offer EvolOS a keyboard, a mouse or a disk, and four of them run at the same time. EvolOS cannot judge requests that a manufacturer made up. A model reviews each program from the workshop first, but it can overlook something, so a wrong program can damage its device. Both ways were tried only with a card reader that QEMU emulates, the workshop with answers that we wrote and with one program of a real model.
- **The list of the hardware** knows devices on PCI and USB. Others, such as many touchpads, are missing.
- **The list of things and introducing devices are new.** They were tested in QEMU, with fake devices that run the code of the real firmware, and tried once with [real boards](adr/0050-devices-talk-directly.md#how-evolos-introduces-them). They have not run on a real PC yet.
- **Automation** has no rules, no groups and no other systems yet. It gets the [values of sensors](adr/0056-automation-beside-devices.md#what-is-built), but does not show or use them. Switching an output there stops the rule that the device has for it, until the device starts again. What was wanted last is saved at most every ten seconds, so switching off or a power cut can lose that much of it. Automation on another EvolOS than the devices was [not tried with real PCs yet](adr/0056-automation-beside-devices.md#how-far-it-is-tested).
- **Introductions** switch nothing without a rule on the first device, and EvolOS cannot write rules yet. EvolOS does not know a permit that somebody gave a device with another tool. A list of devices with introductions can be read only by this version of EvolOS and newer ones.
- **Processors:** x86-64 with a constant clock. Not with 57 bit addresses. Encrypted connections need secure random numbers from the processor. Intel processors from before 2012 have none, and EvolOS does not trust those of AMD processors from before Zen (2017). If the processor has none at all, the [firmware may give them](adr/0061-random-numbers.md), but few firmwares of that time can. This was tried only in QEMU. On all other old PCs, EvolOS loads no models and no newer catalog from the internet, uses none in the cloud, pairs no devices, and shares nothing. The chat with the included model works without them.
- **Web pages:** No sound, no video, and no files in forms. Cookies end when EvolOS restarts, and some logins need more JavaScript than there is. JavaScript is off until a person allows it for a page, and knows only a part of what browsers offer. Only servers with TLS 1.3, and at most four open pages.
- **Models on the stick:** At most eight. The stick has to be FAT32 and must not have been pulled out while something was written. A loading that is interrupted starts from the beginning after a restart. The start compares only the size of a model, not its content.
- **Memory for the model:** At the start, the firmware has to give it in one piece, so a large model then needs much more memory than its size.
- **Only settings, views, kept drivers, paired devices, models and the list of the hardware are saved,** readable for everybody who has the stick. The conversation is gone after switching off. The file of keys is as safe as its passphrase.
