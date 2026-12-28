# ADR 0062: Old devices are analyzed with photos, and the result is shared

- **Status:** The points marked with "decided" were decided by the maintainer on 2026-12-28. The rest is proposed
- **Date:** 2026-12-28
- **Builds on:** [ADR 0029](0029-evolos-embedded.md), [ADR 0053](0053-get-to-know-a-device.md), [ADR 0038](0038-shared-drivers.md)

## Context

Many devices still work, but are too old, or the cloud service behind them is gone. They should get a second life. [ADR 0053](0053-get-to-know-a-device.md) says how EvolOS gets to know a device over USB. Most old devices are in the network instead, or say nothing about themselves. For many, a search finds nothing. Then the search must not be the end.

## Decision

### Four ways

| Way | Meaning | Example |
|---|---|---|
| **On it** | EvolOS Embedded replaces the software. Decided as the goal wherever it is possible | Raumfeld Connector 2 |
| **In front of it** | An ESP32 makes the old device smart, and may also switch it. Decided | A device with a serial port or a remote control |
| **Connect** | The device keeps its software and is used over the network | A camera with a local interface |
| **Parts** | Only parts of it are used | Fans, cases, power supplies |

Five questions lead to the way: Can we support the chip? Is the bootloader open? Is there a way back? Do we know every part that matters? Can somebody get hurt? **A locked bootloader is an answer.** EvolOS breaks no protection, as [ADR 0053](0053-get-to-know-a-device.md#six-stages) says.

### Safety

**Devices with mains voltage inside are never opened. Decided.** EvolOS only helps with a device that gets a low direct voltage from outside. We propose 24 V as the limit, because direct voltage can kill too: the cables of a solar system carry several hundred volts. Before opening, the device is unplugged. A swollen or damaged battery ends the analysis.

### Analysis mode

If nothing is known about a device, EvolOS begins an analysis instead of saying that it found nothing. Decided, with these steps:

1. **The AI leads.** It asks for the label, both sides of the board and single chips, and says what it needs next.
2. **A click takes the photo.** The AI marks chips, connectors and test points on it.
3. **Each statement is proven, likely or unknown,** and names its source. A contact on a photo stays a guess until a person has measured it.
4. **It ends with a way and the next step,** also if that is another photo.

It needs a strong model that can see. The one on the PC cannot. A person agrees before a photo leaves the PC. EvolOS has no driver for cameras yet, so the first version reads photos from the stick. A phone also shows the small letters on a chip better than most webcams.

### What is shared

**Each device gets a folder in [`upcycling/`](../../upcycling), and the photos are not in it. Decided.** They are public in the storage of the website, and the folder only links to them. So the repository stays small.

- The folder names each photo by its SHA-256. Nobody can exchange it unnoticed.
- Before sharing, EvolOS removes the place and all other data in the file, and covers serial numbers, network addresses, codes and passwords. The person sees every photo before.
- A photo becomes public only after a maintainer has looked at it, like everything else that is shared.
- Data sheets and firmware of manufacturers are linked and never copied.
- **What does not work is shared too.** It saves the next person the effort.

### Learn from others, do not copy

**Decided:** projects of others show us what is possible, how a device starts and which parts it has. We take facts, check them against the data sheet and name the source. The code is our own. This also keeps licenses apart that do not fit together.

## Alternatives

- **Photos in the repository.** Everything in one place, but each copy of EvolOS would carry them forever.
- **A repository of its own for devices.** Possible later, if there are very many. Today the drivers and the devices they belong to are better together.
- **Only devices that others have already opened up.** Less work, but then nothing happens for all the others.

## Consequences

- A device like the Connector 2 is more than a microcontroller and less than a PC. It gets EvolOS Embedded, and no level between both.
- Each new processor needs its own start, network and drivers. This is most of the work.

## Open

- How a photo gets from EvolOS into the storage without a key for everybody
- Under which license people share their photos
- The storage itself. The website is not decided yet
