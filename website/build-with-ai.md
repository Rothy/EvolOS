# Build with AI: small tools, games and drivers

## Say what you need

"Split a bill of 86.40 among 4." The answer is not a text but a tool that you can use. The AI fills in a ready-made one or builds a new one. It stays on your PC until you remove it, and one sentence changes it.

![A view that splits a bill among four people](wiki:split-bill.png)

## Build a whole game

A strong model built this Solitaire in EvolOS, with dragging, undo and hints. Now every EvolOS has it. A tool cannot reach your files or the internet, and an endless loop ends with a message instead of a frozen PC.

![Solitaire with piles of cards](wiki:solitaire.png)

## Build a missing driver

EvolOS shows which parts of your PC have no driver. A strong model says what it thinks the device is, and you say yes. Then it writes the driver, and a second look by a reviewer comes before the first start. The reviewer is an AI too, so you have the last word: keep it, or say what is wrong.

![The driver runs. Description, program and review have a check mark. The buttons say Yes, it works and No, correct it](wiki:driver-runs.png)

## Share what you built

It can help everybody with the same wish or the same device. EvolOS asks you the first time and shows each part. After that, it shares new things by itself until you switch that off. People check everything before others get it.

![The question before sharing Solitaire, with each part to choose](wiki:share.png)

## Which model do you need?

| What | Model | Where it was tested |
|---|---|---|
| Fill in a ready-made tool, or build a small one | The one on your PC | In QEMU |
| Build games and boards | A strong one, in your home network or the cloud | In QEMU |
| Write a driver | A strong one, in your home network or the cloud | In QEMU, and once on a real PC, where a driver played a test tone on the [built-in sound](../drivers/audio/hda/SOURCES.md#tried-on-a-real-device) |

You build on the PC in front of you. Programs for microcontrollers, also built with an AI, are [an idea that you can follow](https://github.com/Rothy/EvolOS/issues/13).
