# EvolOS

**A free operating system built around AI. Abilities instead of apps.**

> Open source freed the code. EvolOS wants to free you from the app.

[Full plan](docs/plan.md) · [Try it from a USB stick](docs/usb-stick.md) · [Contribute](CONTRIBUTING.md)

> **Status: vision with an early prototype.** Version 0.1 boots to an `ai>` prompt in QEMU and on a first real PC. It has no kernel of its own, no AI model, no network and no installer yet. Everything below describes where we want to go. "EvolOS" is a working title.

![EvolOS 0.1 running in QEMU, showing detected hardware and the ai prompt](docs/images/boot.png)

*Real screenshot of version 0.1.*

## The idea in 30 seconds

Plug in a USB stick, try it, install it, chat. You say what you need, and EvolOS puts it together from shared building blocks.

### 1. Abilities instead of apps

There should be one shared "Read PDF", not hundreds. It shows up wherever you need it, and everyone improves the same one. The implementation behind it stays replaceable. Games and special software can still be apps.

![Today every app contains its own PDF reader. In EvolOS, chat, mail and files share one ability called Read PDF](docs/images/abilities.svg)

### 2. Every AI task gets its own cell

Programs usually run with all the rights of their user. That is too much trust for an AI agent. In EvolOS, a task starts with no rights and gets only what it needs. The AI makes suggestions; fixed rules decide what is allowed.

![The task Reply to Anna can only read mail from Anna and reply to Anna. Everything else is blocked](docs/images/cells.svg)

### 3. Your data and your choice of AI

Your data belongs to you, not to a device or a vendor. Devices only keep an encrypted cache. The AI model can run on the device, on a computer at home (for example with Ollama) or, only if you approve, in the cloud.

![Devices keep an encrypted cache and connect to storage and an AI model chosen by the user](docs/images/data-and-ai.svg)

## What works today

| | Status |
|---|---|
| Boot from a virtual USB stick via UEFI in QEMU | Works |
| Hardware overview and simple commands | Works |
| Boot on real PCs | Works on the first tested PC (Intel Core i5-7400T, 8 GB, American Megatrends UEFI 2.5, Secure Boot off). More reports welcome |
| Own Rust microkernel and isolated cells | Planned |
| AI model in the home network, then on the device | Planned |
| Shared abilities, stores and AI-assisted builder | Planned |

Read the [full plan](docs/plan.md) for architecture, phases and open decisions.

## Try it

You need [Rust](https://rustup.rs), Python 3 and QEMU with UEFI firmware.

```text
rustup target add x86_64-unknown-uefi
python tests/qemu/boot_test.py
```

This builds EvolOS, boots it in QEMU and tests the prompt. [Test EvolOS locally](docs/testing.md) explains how the test works and how to use EvolOS in a window. To use a real USB stick, follow the [guide](docs/usb-stick.md). Version 0.1 does not write to your disks.

## Free, and staying free

- **The operating system** is licensed under the [GNU GPL v3 or later](LICENSE). Anyone may use, study, change and share it. Anyone who distributes a modified version must pass on the same freedoms.
- **Things around it** may cost money, for example hosting, support or individual servers and abilities. They are optional, and EvolOS must work without them.

Details: [LICENSING.md](LICENSING.md)

## Where we need your thoughts

1. How would you split "PDF" into abilities? Where does one end and the next begin?
2. When should the system ask for permission, and when does asking become noise?
3. Who should decide which implementation of an ability is the default?

Open an issue, disagree with us, or tell us which old device you would like to bring back to life.
