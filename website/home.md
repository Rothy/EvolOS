# The AI-centric operating system

Only what you need, instead of one size fits all. An open AI model that you can replace runs on the PC you already have, without a cloud and without an account.

## Can my old PC run this?

**Probably, even with 2 GB of memory.** A small AI model fits there, and from 4 GB on the one that comes with EvolOS. The PC needs a 64-bit processor from Intel or AMD and UEFI. On an office PC with a processor from 2017, which Windows 11 does not officially support, the AI answers at about 12 tokens per second, without any network.

EvolOS starts from a USB stick and leaves your disks alone until you install it. [Local AI on an old PC](website/local-ai-old-pc.md)

## Is it a Linux?

**No.** Neither Windows nor Linux is underneath, but our own microkernel written in Rust. Every driver and even the AI runs in a cell of its own. If one crashes, it starts again and the others go on.

![The map of cells. The cell for USB is selected and shows its rights](wiki:cells.png)

[See what protects you](/security/)

## What does AI-centric mean?

**The AI takes the place of the old desktop.** You say what you want, instead of looking for the right program, window or setting. The whole computer can use the AI: the chat, the tools it builds for you, the settings, even the search for a missing driver. It proposes, and fixed rules decide what may happen.

You choose where the AI runs, and you can change it at any time:

- **On this PC.** It works without any network.
- **In your home network.** A stronger computer shares its model, for example with Ollama.
- **In the cloud.** You use a service such as Mistral or Microsoft Foundry with your own key.

## I need Solitaire.

**Then say so.** EvolOS has no store with thousands of apps. You say what you need, and the AI fills in a ready-made tool or builds a new one. It stays until you remove it.

![Solitaire in EvolOS](wiki:solitaire.png)

[Build with AI](/features/build-with-ai/) and [more pictures](/tour/)

## Who reads what I write?

**Nobody, as long as you use the model on your PC.** If you choose a stronger model in your home or in the cloud, the line below the input says where your words go.

![A chat with a model in the cloud. Below the input it says that what you write goes over the internet](wiki:cloud.png)

## What about the old gadget in my drawer?

**Maybe it has a second life.** Each device gets a page that says what is inside, what is possible and what somebody has really tried.

{{devices}}

[Upcycling with EvolOS](/upcycling/)

## And my lamps and sensors?

**A small board tells EvolOS what it can do.** Plug it in, give it a name, then ask for it in the chat. Before something can do harm, such as a heater, EvolOS asks you.

![The page of a real board with temperature, humidity, light, pressure and acceleration, and its small screen](wiki:device-page.png)

[Boards](/embedded/), [automation](/features/automation/) and [device management](/features/device-management/)

## Is it finished?

**No, it is an early prototype.** Please do not protect real data with it yet. We say for each part whether it runs on a real PC or only in our tests. [What works today](/status/)

AI coding agents write most of the code. A person directs them, decides and answers for the result.

## How can I help?

**Start it on an old PC and tell us what happened.** That helps most now. You need no programming for it. [Start from a USB stick](docs/usb-stick.md), then [send your report](https://github.com/Rothy/EvolOS/issues/new?template=hardware.yml).
