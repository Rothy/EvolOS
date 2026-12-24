# EvolOS

**A free operating system built around AI. Abilities instead of apps.**

> Open source freed the code. EvolOS wants to free you from the app.

**Do you still need an app to read e-mail?** Most mails are really a slow chat or a task. So why not see them as a chat or a task, right where you talk and work?

EvolOS questions the computer as we have always used it, and looks for better answers. E-mail is only the first question.

[Full plan](docs/plan.md) · [How it works today](docs/architecture.md) · [Try it from a USB stick](docs/usb-stick.md) · [Contribute](CONTRIBUTING.md)

> **Version 0.2** boots its own kernel into a chat with a language model that runs entirely on your PC. Every part has its own isolated cell: each driver, the window and the model. The first abilities come next.

![A chat in EvolOS. The panel on the right shows the cells and what the model cell may do](docs/images/chat.png)

*Real screenshot of version 0.2 in QEMU.*

## The idea in 30 seconds

This is where we are going.

### 1. A computer that does what you need

Today, a generic operating system starts generic apps. Both drag decades of legacy along, and you learn to work the way they do. That made sense while software was expensive to build. AI changes that.

So turn it around: say what you need, and EvolOS puts exactly that together from shared building blocks. Plug in a USB stick, try it, install it, chat.

![Three ships carry the same person with the same finished task. The tankers Windows and Linux are full of apps, updates, drivers, legacy code and edge cases. EvolOS is a small yacht with an AI on board](docs/images/ships.webp)

### 2. Abilities instead of apps

There should be one shared "Read PDF", not hundreds. It shows up wherever you need it, and everyone improves the same one. The implementation behind it stays replaceable. Games and special software can still be apps.

![Today every app contains its own PDF reader. In EvolOS, chat, mail and files share one ability called Read PDF](docs/images/abilities.svg)

### 3. Every task gets its own cell

Programs usually run with all the rights of their user. In EvolOS, every task starts with no rights and gets only what it needs, no matter whether a person, a program or an AI started it. An AI makes suggestions; fixed rules decide what is allowed.

![The task Reply to Anna can only read mail from Anna and reply to Anna. Everything else is blocked](docs/images/cells.svg)

### 4. The hardware you already have

EvolOS should run on as much hardware as possible: the PC that no longer gets a current Windows or macOS, a phone, a Raspberry Pi, even a microcontroller. A powerful workstation can be the AI node for all of them, or take over other heavy work.

### 5. Your data, your AI

Your data belongs to you, not to a device or a vendor. Devices only keep an encrypted cache. The AI is a service you can swap: on the device, on a computer in your network, for example a Mistral server, or, if you approve, on the internet.

![Devices keep an encrypted cache and connect to storage and an AI model chosen by the user](docs/images/data-and-ai.svg)

- **XS, S, M, L or XL:** EvolOS picks the best model for your hardware, or you choose the size. Better models arrive without a system update.
- **Yours to tune:** Experts set the model, quantization, runtime and endpoint by hand.
- **Never in the way:** EvolOS works without an AI too.

## What works today

| | Status |
|---|---|
| Own Rust microkernel with isolated cells | Works on a real PC |
| Drivers for screen, USB keyboard and mouse, each in its own cell | Works on a real PC, even when plugged in while running |
| Driver for PS/2 keyboards | Works in QEMU |
| Chat with an AI model on the device, without a network | Works on a real PC, about 12 tokens per second |
| Ask the AI to change the keyboard layout or the address, restart or switch off | Works in QEMU |
| A crashed cell starts again while the others go on | Works in QEMU |
| Settings that stay on the stick, even after a power cut | Works on a real PC, power cuts tested in QEMU |
| List of your hardware and its drivers, in the chat and as a file on the stick | Works on a real PC |
| Driver for NVMe disks: shows size and partitions, only reads | Works on a real PC with a Samsung disk (`144d:a804`) |
| AI in sizes from XS to XL, chosen for your hardware | Planned |
| Network that finds its address, checks the way into the internet and says what is wrong | Works on a real PC, faults tested in QEMU |
| Driver for [25 network cards of Intel](drivers/net/e1000e/driver.toml), such as the I219 on many mainboards | Online on a real PC with the I219-V (`8086:15b8`), the others are ready to try |
| Stronger AI models in the home network, such as Ollama: found, approved by you, and the PC goes on alone without them | Works in QEMU, also with a real Ollama |
| Shared abilities, stores and AI-assisted builder | Planned |

The real PCs are an HP and a Lenovo ThinkCentre M710q, both with an Intel Core i5-7400T and 8 GB of memory. They start from a USB stick, with Secure Boot off. [Tell us about yours](CONTRIBUTING.md#ideas-and-questions).

Read the [full plan](docs/plan.md) for architecture, phases and open decisions.

## Try it

You need [Rust](https://rustup.rs), Python 3.11 or newer and QEMU with UEFI firmware.

```text
python tools/model.py
python tools/run.py
```

The first command downloads the language model once (about 1.1 GB). The second builds EvolOS and opens it in a window. Open **EvolOS** at the top left and crash a cell to see what happens.

[Test EvolOS locally](docs/testing.md) explains more. To use a real USB stick, follow the [guide](docs/usb-stick.md). EvolOS does not write to the disks in your PC. The build uses a target with Linux in its name, but only for the file format. There is no Linux in EvolOS.

## Free, and staying free

- **The operating system** is licensed under the [GNU GPL v3 or later](LICENSE). Anyone may use, study, change and share it. Anyone who distributes a modified version must pass on the same freedoms.
- **Things around it** may cost money, for example hosting, support or individual servers and abilities. They are optional, and EvolOS must work without them.

Details: [LICENSING.md](LICENSING.md)

## Where we need your thoughts

1. How would you split "PDF" into abilities? Where does one end and the next begin?
2. When should the system ask for permission, and when does asking become noise?
3. Who should decide which implementation of an ability is the default?

Open an issue, disagree with us, or tell us which old device you would like to bring back to life.
