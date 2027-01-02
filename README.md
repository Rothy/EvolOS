# EvolOS

**The AI-centric operating system. Only what you need, instead of one size fits all.**

Every feature you never use still needs updates and can have security holes. EvolOS starts small, and the goal is to add only what this device is for. An open AI model of your choice runs on the PC you already have, without a cloud and without an account.

Plug in a USB stick, start the PC, chat. There is no Windows and no Linux underneath, but our own microkernel written in Rust. Every driver and even the AI runs isolated from the rest. On an office PC with a processor from 2017, which Windows 11 does not officially support, the AI answers at about 12 tokens per second, without any network.

![A chat in EvolOS. The panel on the right shows the cells and how they are connected](docs/images/chat.png)

*Real screenshot, taken in QEMU. Every part of EvolOS runs in a cell of its own, also the AI.*

[evolos.org](https://evolos.org) · [Try it](#try-it) · [Start from a USB stick](docs/usb-stick.md) · [How it works today](docs/architecture.md) · [Full plan](docs/plan.md) · [Contribute](CONTRIBUTING.md)

## Why start again?

A tablet that only plays films still downloads updates of several gigabytes, for features nobody uses on it. Today's systems come from a time when one system had to do everything for everybody. All of that has to be stored, updated and protected, on every device.

EvolOS starts from the other end: **a small core, an AI you can talk to, and only what this device is for.** The way in is neither a command line nor a desktop, but a chat. Yes, that means writing everything new. In return, nothing has to be the way it was before AI.

## 1. No more picking sides

Windows, macOS or Linux? Today you pick a side, and your apps, your files and your habits are tied to it. EvolOS is not one more side. The goal is one system for everything you own: the PC that no longer gets updates, the phone, the Raspberry Pi.

And nobody can take it away from you. The GPL keeps it free, and everyone who contributes keeps their rights. Not even the founder can close what others have built without their consent.

## 2. Say what you need, not which app

Why does every app bring its own PDF reader? In EvolOS there should be one shared "Read PDF" that shows up in chat, mail and files. You say what you need, and the system should put it together from such abilities. Whoever improves one improves it for everybody. Apps remain for special cases, such as games.

The goal for a new device: install EvolOS and say what you want to do with it. EvolOS checks what that takes and which abilities already exist. What is missing gets built, and you can share it with everyone. The first step works today: say which small tool you need, and the AI fills in a [ready-made one](views/catalog) or builds a new one.

![The goal: today every app contains its own PDF reader. In EvolOS, chat, mail and files share one ability called Read PDF](docs/images/abilities.svg)

## 3. An AI you do not have to trust

Elsewhere, an AI often gets everything its user may do. In EvolOS **the AI proposes, and fixed rules decide.** The model on your PC sits in a cell of its own, with no way into the network or to your disks. It can ask to restart the PC, but that always needs your yes.

This is how everything should work here: each task starts with no rights and gets only what it needs, no matter whether a person, a program or an AI started it.

![The goal: the task Reply to Anna can only read mail from Anna and reply to Anna. Everything else is blocked](docs/images/cells.svg)

## The leap at a glance

| | Computers today | EvolOS |
|---|---|---|
| **Programs** | Hundreds of apps, each with its own version of everything | Shared abilities, put together for what you need |
| **Rights** | A program may do almost anything you may do | Every part has its own short list of rights ✓ |
| **When a driver crashes** | Often the whole computer stops | Its cell starts again, the rest goes on ✓ |
| **AI** | A service of a company, added on top | Part of the system, on your PC, replaceable ✓ |
| **A weak PC** | Slow, then waste | Uses the stronger AI of another computer at home ✓ |
| **Your data** | Tied to a device or a vendor | Where you decide, reachable from all your devices |
| **Who decides** | Mostly a few large companies | You, and everyone who takes part |

✓ [works today](#what-works-today), the rest is where we are going. [The plan](docs/plan.md) shows the way.

![The goal: devices keep an encrypted cache and connect to storage and an AI model chosen by the user](docs/images/data-and-ai.svg)

## What works today

| | Status |
|---|---|
| Own Rust microkernel with isolated cells | Works on a real PC |
| Chat with an AI model on the device, without a network | Works on a real PC, about 12 tokens per second |
| Screen, and a USB driver for keyboard and mouse, each in its own cell | Works on a real PC, even when plugged in while running |
| Network that finds its address, checks the internet connection and says what is wrong | Works on a real PC, faults tested in QEMU |
| [Several network cards at the same time](docs/adr/0064-several-lines-at-once.md): new connections prefer the faster one and use another one if it fails | Works in QEMU |
| Driver for [25 Intel network cards](drivers/net/e1000e/driver.toml), such as the I219 on many mainboards | Online on a real PC with the I219-V (`8086:15b8`), the others are ready to try |
| Driver for [14 Intel network cards with 2.5 gigabits](drivers/net/igc/driver.toml), the I225 and I226 | Ready to try, tested only with a simulated card |
| Wi-Fi with WPA2 and WPA3, and drivers for Intel cards [from the AX200 to the AX211](drivers/net/iwx/driver.toml) and for [older ones](drivers/net/iwm/driver.toml) such as the 3165 and the 7265 | Ready to try, tested only against a simulated card and network |
| Driver for NVMe disks: shows size and partitions | Works on a real PC with a Samsung disk (`144d:a804`) |
| [Installing on an NVMe disk](docs/usb-stick.md#install-evolos-on-a-disk) after a clear yes, starting without the stick, and [updates](docs/adr/0049-updates.md) from GitHub | Works on a real PC, power cuts and going back tested in QEMU |
| [Sound that is built into the PC](docs/adr/0074-sound.md), with a volume and a melody to try it | Works in QEMU, where a test looks for gaps in what was played. Ready to try on a real PC |
| [Music from a stick](docs/adr/0074-sound.md#the-player): MP3, FLAC, Ogg Vorbis and WAV, with one bar for what plays | Works in QEMU. Ready to try on a real PC |
| [Parts that come when you need them](docs/adr/0080-parts-that-come-when-needed.md): a new EvolOS starts without the player, and adds it when you ask for music | Works in QEMU for the player, the other parts follow |
| Settings that stay on the stick, even after a power cut | Works on a real PC, power cuts tested in QEMU |
| List of your hardware and its drivers, in the chat and as a file on the stick | Works on a real PC |
| Stronger AI models in the home network, such as Ollama: found, approved by you, and the PC carries on without them | Found from a real PC, answers tested in QEMU, also with a real Ollama |
| Models from [Mistral and Microsoft Foundry](docs/usb-stick.md#use-a-model-in-the-cloud) with your own key, kept in an encrypted file on the stick | Foundry works on a real PC, Mistral in QEMU with the real service |
| [EvolOS Setup](views/setup) at the first start and behind the gear: keyboard, time zone, AI model, network and hardware | Works in QEMU |
| A small tool for a wish, such as "I need a tool to split a bill of 86.40 among 4": the AI fills in a [ready-made one](views/catalog) or builds a new one | Works in QEMU, and how good a new one gets depends on the AI model |
| Clock that asks several time servers and believes none alone | Works in QEMU |
| Ask the AI to change the keyboard layout or the address, restart or switch off | Switches off a real PC, the others tested in QEMU |
| Say what you want instead of looking for the button: [a setting, a page, or a thing by its name](docs/adr/0079-the-ai-can-do-what-a-person-can.md), such as a song, an AI model or a device. Whatever cannot be taken back waits for your yes | Tried in QEMU with songs, AI models and devices. Names need a stronger AI model than the one on the PC, and some buttons are still missing |
| A crashed cell starts again while the others go on | Works in QEMU |
| Encrypted connection to GitHub | Works in QEMU with the real GitHub |
| Microcontrollers with [EvolOS Embedded](embedded/README.md): [paired over USB](docs/testing.md#manage-a-device), then used over the home network | Works in QEMU, also with a real ESP32-C3 and ESP32 |
| [Several EvolOS in one unit](docs/adr/0051-units.md): up to four know the same devices, you can change them at each one, and another one can take over | Works in QEMU with simulated devices, not tried with several real PCs |
| [Operate another EvolOS](docs/adr/0073-operate-another-evolos.md) of the unit: see its screen, use its mouse and keyboard, restart it. Whoever sits there decides whether that is allowed, and can stop it | Works in QEMU, not tried with real PCs |
| [Automation](docs/adr/0056-automation-beside-devices.md): all outputs and contacts by room, groups, and one sentence such as "Turn the lamp on 30 minutes before sunset", which you [see as a net](docs/adr/0057-the-net-of-automations.md) before you save it | Works in QEMU. Switching was tried with a real board too |
| [Tasks](docs/adr/0059-monitoring-and-tasks.md): what a sensor noticed stays in a list until somebody has taken care of it | Works in QEMU |
| A view of your rooms from one sentence, and [kiosk mode](docs/adr/0058-views-on-devices.md), in which a screen shows only this view | Works in QEMU, on the EvolOS itself and not yet on other ones |
| A strong AI model [writes a driver](docs/adr/0035-workshop-for-drivers.md) for a USB device or [almost every PCI device](docs/adr/0069-drivers-for-pci-without-vt-d.md), after one yes, and a [reviewer](docs/adr/0062-reviewer-for-drivers.md) checks it before it starts. What works [stays with its device](docs/adr/0037-drivers-that-stay.md), and others can load it from a [signed list](docs/adr/0054-drivers-from-a-signed-list.md) | Works in QEMU, also with a program that a real model wrote. On a real PC, one driver [played a test tone](drivers/audio/hda/SOURCES.md#tried-on-a-real-device), others are ready to try |
| The live picture of a [USB camera](docs/adr/0063-cameras.md), on only while you look at it. If one does not follow the standard, a model can [write its driver](docs/adr/0067-own-drivers-for-cameras.md) | Works in QEMU with cameras that we wrote ourselves, not tried with a real one |
| The AI finds a [second life for an old device](upcycling/README.md): it searches the web, asks for photos and leads through what is possible | Works in QEMU with the real Claude and photos of a gateway, up to the first step at the device. Ready to try with a real device |
| Driver for PS/2 keyboards | Works in QEMU |

The real PCs are an HP and a Lenovo ThinkCentre M710q, both with an Intel Core i5-7400T and 8 GB of memory. They start from a USB stick, with Secure Boot off. [Tell us about yours](CONTRIBUTING.md#ideas-and-questions).

**Built to be doubted.** Every night with new changes, a hostile cell tries to break out, 450,000 random steps try to confuse the kernel, and a test uses EvolOS like a person while it crashes cells and cuts the power. Every register constant in the drivers for USB, disk and network [has a source](drivers/README.md): specifications and, for the start of Intel network cards, [Intel's driver in FreeBSD](drivers/net/e1000e/SOURCES.md). [How we test](docs/testing.md)

**Built with AI, and open about it.** AI coding agents write most of the code. A person directs them, decides and answers for the result. The language model runs on an engine that started as [NightRun](vendor/nightrun/README.md).

**Not proven yet.** Nobody has audited the kernel independently, and on many PCs, a driver that was taken over could still [reach all memory](docs/architecture.md#known-limits). Please do not protect real data with EvolOS. If you know kernels, [your review](https://github.com/Rothy/EvolOS/issues/3) helps most.

## Try it

You need [Rust](https://rustup.rs), Python 3.11 or newer and QEMU with UEFI firmware.

```text
python tools/model.py
python tools/run.py
```

The first command downloads the language model once (about 1.1 GB). The second builds EvolOS and opens it in a window. Open **EvolOS** at the top left and crash a cell to see what happens.

[Test EvolOS locally](docs/testing.md) explains more. To use a real USB stick, follow the [guide](docs/usb-stick.md). EvolOS does not write to the disks in your PC unless you install it there. The build uses a target with Linux in its name, but only for the file format. There is no Linux in EvolOS.

## Free, and staying free

The operating system is licensed under the [GNU GPL v3 or later](LICENSE): use it, study it, change it, share it, and pass on the same freedoms. Services around it, such as hosting or support, may cost money, but EvolOS must work without them. [Details](LICENSING.md)

## Where we need your thoughts

1. How would you split "PDF" into abilities? Where does one end and the next begin?
2. When should the system ask for permission, and when does asking become noise?
3. Who should decide which implementation of an ability is the default?

Open an issue, disagree with us, or tell us which old device you would like to bring back to life.
