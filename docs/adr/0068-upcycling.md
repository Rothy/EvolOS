# ADR 0068: Old devices are analyzed with photos, and the result is shared

- **Status:** Accepted by the maintainer on 2027-01-02. The points marked with "decided" were decided on 2026-12-28. The analysis mode is built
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

A device is a PC inside more often than it looks: thin clients, mini PCs, media players and network storages. With a 64-bit processor of Intel or AMD, UEFI and enough memory, EvolOS itself starts there from its stick.

### How software gets onto a device

> "reviewe was da am besten rein sollte, vielleicht aiuch noch mehr möglichkeiten, um diese Geräte mit evolOS bespielen zu können und füge es bitte ein"

In English: review what fits best there, perhaps also more ways to put EvolOS onto these devices, and add it. The maintainer asked for this on 2026-12-31. The order below was accepted on 2027-01-02. It begins with what costs a person the least, and the AI takes the first one that is open:

| | Way in | Needs |
|---|---|---|
| 1 | The maker allows it: a setting, a mode for developers, an official way to unlock it | Nothing |
| 2 | The page for updates, or an update from a stick or a card. Open firmware of others for exactly this model shows what is possible | Nothing |
| 3 | Starting from a stick, a card or the network, as [U-Boot](https://docs.u-boot.org/en/latest/develop/distro.html) does on many small computers. The [Connector 2](../../upcycling/raumfeld/connector-2/README.md) takes this way | A stick |
| 4 | The loader in the chip itself. An [ESP32-C3](https://docs.espressif.com/projects/esptool/en/latest/esp32c3/advanced-topics/boot-mode-selection.html) starts it if one pin is low at the start, and an [STM32](https://www.st.com/resource/en/application_note/an2606-stm32-microcontroller-system-memory-boot-mode-stmicroelectronics.pdf) has one too | Often an open case |
| 5 | A serial port on the board, which names the chip and its loader | The [helper](0071-one-helper-for-old-devices.md) |
| 6 | Exchanging a memory card or module in a socket | A second card |

If none of them is open, an ESP32 takes the place of the old computer inside, or sits in front of the device.

- **USB comes before the helper.** The AI can ask the person to connect the old device to the PC. The page shows what appears, and the AI gets it after a click: name, numbers and kinds, and nothing that was there before. After a start of the PC, the page first waits until no more devices of the PC arrive, because none of them is the old device. The device stays closed. EvolOS only reads what each USB device says about itself, which is the stage "Recognized" of [ADR 0053](0053-get-to-know-a-device.md#six-stages).
- **The AI proposes the helper by itself** if 1 to 3 lead nowhere or nobody can tell without the contacts, and says why in one sentence.
- **The way back comes first.** Before the old software is replaced, the AI looks for a file of the maker or a copy of the old content, and says so if there is none.
- **EvolOS itself writes only to an ESP32-C3 so far.** For the other ways, the AI says what a person needs.

### Safety

**Devices with mains voltage inside are never opened. Decided.** EvolOS only helps with a device that gets a low direct voltage from outside. We propose 24 V as the limit, because direct voltage can kill too: the cables of a solar system carry several hundred volts. Before opening, the device is unplugged. A swollen or damaged battery ends the analysis.

### Analysis mode

If nothing is known about a device, EvolOS begins an analysis instead of saying that it found nothing. Decided, with these steps:

1. **The AI searches the web first,** for lists of parts, exploded views and photos of the board.
2. **It says that it has a lead, but not which one.** It asks for photos that confirm it, one at a time. The device can be another version than the one on the web, and looking together is more exciting than reading a result.
3. **It shows two or three ways,** what the person gets from each and how long it takes.
4. **It leads through the chosen way,** one step at a time.

**The AI does the work, not the person. Decided.** The person sees results in short sentences and is asked for help only where hands and eyes are needed. What the AI knows about chips and contacts is behind "Details". There, each statement is proven, likely or unknown, and names its source. A contact on a photo stays a guess until a person has measured it.

It needs a model that can see and search. So far, that is only Claude in the cloud. It reads photos from the folder `EVOLOS\PHOTOS` on the stick, because a phone shows the small letters on a chip better than most webcams. An EvolOS that is installed on a PC takes them from a stick that is plugged in. It does not use the [picture of a camera](0063-cameras.md) yet.

A person finds it as **Upcycling** in the menu, beside the other views that they use, or writes `upcycle`. Decided on 2026-12-31. Both lead to where the person left it.

How it is built:

- **[`analysis`](../../services/analysis) holds no rights.** It reads photos of any origin and answers that quote the web, so it must not reach anything else. The storage reads the photos for it, and its questions go through the chat to the model, like those of the [workshop](0035-workshop-for-drivers.md).
- **It makes each photo new.** So the place, the time and all other data in the file stay on the PC. A photo leaves the PC only when the person selects it.
- **The rules for safety are in the program and not only in the question to the model.** The warning about mains voltage is on every page that asks for something. An answer that does not say whether the device has to stay closed counts as none.
- **What others know comes first.** The folders of [`upcycling/`](../../upcycling) are part of `analysis`. If the words of the person fit a device there, the model reads its folder with the first question. So nobody begins again, no server learns which device a person has, and photos still have to confirm that it is the same version. New folders arrive with the next version of EvolOS.
- **An analysis stays.** After each answer, the chat puts it next to the views, without the photos. They are on the disk that EvolOS runs from: the stick, or the disk in the PC after installing. Only `analysis` knows what the text means. One device at a time.
- **A helper measures where a photo is not enough.** EvolOS [makes it from an ESP32-C3](0071-one-helper-for-old-devices.md#in-an-analysis) if the person has none, and gives the values to the model.
- **Words are enough where they are enough.** For a question such as which tools a person has, there is a page of its own with the field for the answer, and no photo.
- **The model remembers nothing.** Each question brings its own notes and what happened so far. So a conversation in the chat and an analysis do not mix.

### What is shared

**The person is asked at the beginning whether they want to share the results. Decided** on 2026-12-29:

> "Vielleicht sollte beim ersten Schritt upcycling nachgefragt werden, ob man die Ergbenisse mit der Community teilen möchte, das sparte allen beim nächsten Mal Zeit."

In English: perhaps the first step should ask whether the person wants to share the results with the community, which saves everybody time the next time.

It is a box, and it is ticked at first, because [sharing is on](0024-sharing.md#sharing-is-on-at-first) unless something is private. A tick sends nothing by itself: when the person leaves the device or is done, EvolOS shows every letter of the text and asks. Whoever removes the tick is not asked and still finds the button **Share** in the analysis. The text is the name of the device and the notes of the AI. It goes the way of [views and drivers](0024-sharing.md), as an issue in the name of the person. No program turns it into a folder yet, so a maintainer reads it and does that. The setting for sharing has no kind of its own for this, because the box asks each time.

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
- **Tried once with a real model,** on 2026-12-29 in QEMU: Claude Sonnet 5.6 and photos of an [IKEA gateway](../../upcycling/ikea/tradfri-gateway-e1526/README.md). It named the main module and its processor correctly, offered three ways and began to lead through one. It offered the ways before it had read the main chip, so the rules now ask for that first. These new rules, and those about the ways in, have not been tried with a real model. Nobody has followed the steps at a device yet.

## Open

- How a photo gets from EvolOS into the storage without a key for everybody
- Making a folder for [`upcycling/`](../../upcycling) from a shared issue with a program
- Sharing photos
- Photos from a phone without carrying the stick, and photos with a [camera](0063-cameras.md) at the PC, which today shows its picture to no other cell
- Under which license people share their photos
- The storage itself. The website is not decided yet
