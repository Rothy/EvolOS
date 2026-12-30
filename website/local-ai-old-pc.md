# Local AI on an old PC

**An old PC can run an AI model by itself, without a cloud and without a special graphics card.** On an office PC with an Intel Core i5-7400T from 2017 and 8 GB of memory, EvolOS answers at about 12 tokens per second, without any network. That is faster than most people read. Windows 11 does not officially support this processor.

![The start of EvolOS: Your chat stays on this PC](wiki:welcome.png)

## What does the PC need?

A 64-bit processor from Intel or AMD, UEFI and 4 GB of memory for the model that comes with EvolOS. With 2 GB, the smallest model still fits. We measured this in QEMU. The real PCs we have tried so far have 8 GB. EvolOS starts from a USB stick and leaves your disks alone until you install it. [What your PC needs](../docs/usb-stick.md#what-you-need)

## Which AI model fits?

EvolOS recommends one that fits your PC. All of them are open, and you can change the model at any time.

{{models}}

The memory is the size at which each model started in our tests in QEMU. A real PC can need a little more. [All measurements](../services/model/README.md#tested-models)

## What can a small model do?

It answers everyday questions, helps with short texts and fills in small tools that you ask for. It knows less than a large model in the cloud and makes more mistakes, so check what matters. If you need more, a stronger computer in your home or a service in the cloud can answer instead.

## When is something else the better choice?

- **You want to keep Windows or Linux on this PC.** A program such as Ollama or LM Studio runs a model there.
- **Your PC has a strong graphics card.** EvolOS computes only on the processor today, so such a program is faster.
- **You need a finished system.** EvolOS is an early prototype. [What works today](../README.md#what-works-today)

EvolOS is for the PC that has no other job any more: the AI is the system, and nothing else has to be installed or looked after.

## How do I start?

You prepare a USB stick on another PC, then start the old one from it. Today that takes a few commands, because you build EvolOS and load the model yourself. [Start from a USB stick](../docs/usb-stick.md), then [tell us how fast it is on your PC](https://github.com/Rothy/EvolOS/issues/new?template=hardware.yml).
