# ADR 0027: One service manages the paired devices

- **Status:** Accepted by the maintainer on 2027-01-02
- **Date:** 2026-12-26

## Context

EvolOS should manage other devices: know which ones belong to it, show them, and read and switch what is connected, by a button or by an order in the chat ([issue 10](https://github.com/Rothy/EvolOS/issues/10)). [Pairing](0030-pairing.md) decides how both sides know each other. This decision is about the side of EvolOS.

Two things shape it:

- **There can be hundreds of devices.** Finding one is the main task, not controlling a home. Rules, rooms and scenes are not part of it.
- **Every EvolOS can be managed, small or large.** A microcontroller and a computer are in the same list, with the same page, rights and rules. The type is only something to filter by.

The list, the rights and the rules for each wish exist in [`services/devices`](../../services/devices/src/lib.rs), the view in [`views/devices`](../../views/devices/src/lib.rs). EvolOS reaches a device with EvolOS Embedded over the network, and the boot test does so with a fake one. EvolOS pairs a device [over USB](0030-pairing.md#how-evolos-does-it). A computer with EvolOS cannot be paired. It joins a [unit](0051-units.md) instead.

## Decision

### One kind of device that says what it offers

No part of the management asks whether something is a microcontroller or a computer. Each device says what it offers, and its page has a part for each:

| Offer | EvolOS Embedded | EvolOS | State |
|---|---|---|---|
| Functions to read and switch | Yes | Later, if it has any | In the service and the view |
| Screen | Only with a display | Yes | The picture of a small display is on the page. The screen of a computer has a view of its own, see [ADR 0073](0073-operate-another-evolos.md#the-screen) |
| Programs and setup | Description, [updates](0028-updates-for-devices.md) | Views and abilities in a cell | Decided here, not built |
| Secrets | A few, one by one | Yes | Decided here, not built |

**The screen is for people.** A device with a small display shows its picture on its page. The page of a computer opens with its state, and one click leads to its screen, because looking can disturb somebody there. A model uses the [actions](0013-one-list-of-actions.md) of a device. It never sees the screen and never clicks in it, because there it could answer the questions that are meant for a person.

While somebody watches, the screen of the other computer says so and offers to stop, see [ADR 0073](0073-operate-another-evolos.md).

**Programming from far away** changes data and signed programs, never the kernel. On EvolOS, a view or an ability runs in a cell with only the rights that its task needs. Code that nobody reviewed never gets the rights of the kernel.

### Tags and folders

- A tag is one word such as `important`, or has a group: `Place: Berlin`. A device has at most eight, and one of each group.
- **Folders are made of groups.** A person chooses up to three, for example Place, Room and Type. No folder is saved and no device is moved: other groups give other folders at once. A device without a tag of the group stays beside the folders.
- Whoever searches or filters by state sees all devices below the open folder at once.
- All devices in the list can get a tag together, otherwise nobody would do it for hundreds.
- **A tag never gives a right.** Otherwise a device in the wrong folder could be used by the wrong person. Rights for a whole folder are set by a person, who sees and confirms the devices. A device that gets the tag later does not get these rights.

### Secrets

The keys of EvolOS lie in `EVOLOS/keys.kdbx`, which only its cell `keys` opens ([ADR 0025](0025-models-in-the-cloud-and-keys.md)). This file stays the source, but it is not what devices get:

- Whoever can open it has all secrets. A device gets only the ones that a person chose for it.
- An ESP32-C3 has 400 KB of memory. KeePassXC normally needs 64 MB to open such a file.

So one EvolOS hands them out:

- **Best is not to hand out at all.** The device asks through the EvolOS that has the secret. This can be ended at any time.
- **Otherwise one secret for one device.** The cell `keys` encrypts it for the key of this device. The chat, the cell `devices` and the network see only encrypted bytes. The cell `devices` says who the device is, so `keys` shows its name and key in the question to the person. This is not built. **The password of a Wi-Fi is the exception:** the cell `devices` sees it for a moment, see [ADR 0076](0076-wi-fi-for-devices.md#the-cell-devices-sees-the-password-for-a-moment). One yes of a person can also [move several devices](0077-another-wi-fi-for-a-group.md) to a Wi-Fi.
- Only a person hands out a secret, never a model and never a tag. A tag can decide which Wi-Fi a device should have, but it gets the password only after a press that names this device.
- The list says which device got which secret. **Taking back does not delete it for sure.** The view says that it has to be replaced at its provider.
- A computer with EvolOS keeps it only in memory and gets it again after a start, so the stick still holds no key except in `keys.kdbx`. A microcontroller has to keep its Wi-Fi password in its memory, where whoever holds the device can read it. So it should get only secrets that are worth no more than itself.

### A cell of its own

The new cell `devices` in `services/devices` keeps the list, holds the connections and checks every request. It gets no right from the manager, only channels:

```text
    chat ---- devices ---- network ---- device
      |        |   |
      |        |   +------ storage, usb, keys
      |        |
      +---- automate
```

| Channel | Content |
|---|---|
| `Devices`, with the chat | Requests of the user, and what the list shows |
| `DeviceConnections`, with the network | Open, send and close, like the connections of the picker |
| `UnitConnections`, with the network | The other managers of a [unit](0051-units.md) |
| `DeviceList`, with the storage | What has to survive a restart |
| `Serial`, with the USB driver | What is [plugged in](0032-devices-over-usb.md) |
| `DeviceWifi`, with `keys` | The password of one Wi-Fi for one device, at the [cable](0076-wi-fi-for-devices.md) or [over the network](0077-another-wi-fi-for-a-group.md), and whether it worked |
| `Control`, with [Automation](0056-automation-beside-devices.md#what-is-built) | Names and states of outputs and contacts, and wishes to switch. No key and no address |
| Manager | As for every cell |

It alone holds the private key of EvolOS and speaks Noise. The chat never sees the key, and the network sees only encrypted bytes.

The network connects this cell only to the home network and only to the port of EvolOS Embedded. So a flaw in it leads neither into the internet nor to other servers at home. The picker cannot reach devices.

The device listens with TCP on port 48630 and holds [four connections](0050-devices-talk-directly.md#consequences). Connecting and the first request together may take five seconds, so the service asks at once. The device ends a connection after 30 seconds without a message, so the service asks for the state before that. The first packets after a device joined its Wi-Fi can get lost, so one failed try means nothing.

The network service holds eight connections for everything, so EvolOS cannot stay connected to hundreds of devices. The service visits them in turn with a few connections, asks for the state and ends the connection. At most six are connected at a time. A device that a person or the chat uses goes first. In the queue of a device, the chat comes first. The rest [takes turns](0056-automation-beside-devices.md#what-is-built). An order waits up to eight seconds for its connection, because one try can get lost. "Connected" in the list therefore means that the last visit worked.

### The key is the identity, an address is only a hint

- A device is found in the list by its public key. Name, network, address and the number from the factory can all change or be copied.
- An address is an `IpAddr` with a port, never four bytes. The list keeps the last few that worked, of both kinds, and tries them in turn.
- Whoever answers there without the right key is a stranger. EvolOS sends no request and shows "Does not accept this EvolOS". A device that has removed this EvolOS looks the same from outside, so the text does not claim to know which of both it is. The entry stays.
- A new address needs no consent, because it gives nobody access.

The network service speaks only IPv4 today. Until it learns IPv6, it refuses such an address with a reason of its own, and the view says so. The messages between the cells do not change then. For IPv6, "at home" cannot be read from the address alone, so the network decides it by its own prefixes. An address that is valid only on one link also needs its network card, which the network adds.

### What the device says and what a person says

Both are kept and shown apart:

| From the device | From a person |
|---|---|
| Chip, firmware, last start, functions with their pins, measured state | Name of the device, what is connected, whether it can do harm |

"Last contact" is counted since the start of EvolOS. After a restart, it says "Not since EvolOS started" until the device answers.

The service asks for the functions after each connection and again right before each reading, switching and describing. A new device has functions that nobody has seen, so a person confirms them once. If they differ from what a person last confirmed, for example because somebody used the cable, the view shows the difference, and nothing more is done on this device until a person confirms it. Otherwise "garden light" could suddenly be the heater.

What a device sends is data. Texts have a fixed length and only the characters that names may have. The model gets the names of functions and measured states, no other text of the device.

### Rights

Three rights exist today. They were made for microcontrollers and are too coarse for a computer: who may see that it runs should not see its screen. They become five:

| Right | Allows | Today |
|---|---|---|
| See the state | Values, version, network | Observe |
| See the screen | The picture, without input | None |
| Operate | Switching, mouse and keyboard | Control |
| Program | Setup, programs, updates | Develop |
| Receive secrets | Only the ones a person chose for this device | None |

**Operating a computer is everything,** also agreeing to its questions. [Each computer decides](0073-operate-another-evolos.md) who may do it.

The new form changes `Rights` in `sdk/device` and the owners that devices have saved. A new firmware has to read the old form, and may write the new one only after its trial, or the old firmware could not read it after going back. Whoever has an old right gets only the new right beside it in the table. A computer of a unit keeps the choice for itself and does not need the new form.

Until then, these three apply:

| Right | Allows |
|---|---|
| Observe | Reading the state of functions and of its network |
| Control | Switching |
| Develop | Describing what is connected, changing its name and network, [new firmware](0055-firmware-from-evolos.md), [introducing it to another device](0050-devices-talk-directly.md#how-evolos-introduces-them) |

- None includes another. Whoever has only Control can switch and sees the state in the answer, but reads nothing else.
- Every owner may ask what the device is and which functions it has. Without that, EvolOS could not notice that a function changed.
- Describing needs Develop, because a wrong description can switch on a motor or a heater.
- **They are checked twice.** The service refuses before it sends anything, and the device refuses by its own list of owners. The device sets the limit: EvolOS can use less than that, but gets more only over the cable.
- **Only a person gives them,** with a click in the view. No action for it exists, so no model can even ask. An order such as "allow switching" opens the view.
- After pairing, only Observe is on.

### Actions for the chat

**A larger model is the normal case, the small one on this PC the exception.** The actions are made for a model that understands them. The small one gets only what fixed rules can hold.

Four actions in the form of the [list of actions](0013-one-list-of-actions.md), but in [a list of their own](../../sdk/actions/src/devices.rs), because a model learns them only with a device. The first three exist. The chat sends their description and the names together with a question, so nothing about devices is in the fixed instructions of a model.

| Action | Values | Right | Asks |
|---|---|---|---|
| `show_devices` | None. If the message names a device, its page opens | None | Never |
| `read_device` | Function | Observe | Never |
| `switch_device` | Function, on or off | Control | See below |
| `describe_device` | Function, pin, input or output | Develop | Always |

- The function is a name that a person gave, such as "garden light". The user must have written it, and it must exist. If several devices have it, the message has to name the device too, or EvolOS asks for it.
- Only `describe_device` knows a pin, and its number must come from the user. The card shows the whole description, because the device replaces it as a whole.
- **Switching asks unless a person said that the function is harmless** and named it in the order. Without this statement, or if it can do harm, a card asks each time. For something that can do harm, the button in the view asks too.
- A plain order such as "Turn on the garden light" follows fixed rules and works without a model.
- The answer names the state measured at the pin, not the wish: "The garden light is on." This proves the level at the pin, not that the lamp shines.
- If no answer comes after a switch, EvolOS says that it does not know the state, and reads it as soon as the device can be reached. It never repeats a switch by itself.

EvolOS already calls the parts of the PC devices, in `show_hardware`. The descriptions need words that keep both apart.

| | Larger model | Small model on this PC |
|---|---|---|
| Sees the actions for devices | As soon as a device is paired | Only if the message names a function or a device from the list, or asks for "my devices". Fixed code decides that, not the model |
| Can choose | All four | `show_devices`, `read_device`, `switch_device` |
| Names of functions | Gets the ones that fit the message, at most 20, and how many more there are. The service checks its choice | Can write only the names found in the message, nothing else leaves the model |
| Switching something harmless | Without a card if the user named it | Always with a card |
| Describing | Fills in the card | Opens the view, where a person does it |

So the small model decides only between a few finished choices, and without a device it reads nothing more than today. The names of functions go to a model on another computer only if the user approved that computer.

### What Automation may ask

[Automation](0056-automation-beside-devices.md) is a cell of its own and has no way to a device. It can only ask this service to switch an output. The same rules hold as for the chat: the right to control, and functions that a person accepted.

If nobody called the output harmless, the service asks the person itself, through the chat. It does not believe Automation that somebody agreed. How it works in detail and how far it is tested is in [ADR 0056](0056-automation-beside-devices.md#what-is-built).

### The view

`views/devices` runs in the cell of the chat, like Setup. It opens by an order. Before a device is paired or plugged in, "show devices" still means the parts of this PC. A way from Setup is still missing. It has two parts: a list to find a device, and a page for each device.

```text
  Devices
  [ Search by name, tag, type or version                              ]
  [ All 312 | Needs you 1 | Connected 287 | Not reached 25 ]   [ Every type | EvolOS | Embedded ]
  Folders: Place, Room     Filter by tag     Tag these 312

    Name           Tags         Type        Version    State
  > Berlin                                             104 devices
  > Hamburg                                            104 devices
  o Balcony                     Embedded    0.2.0      Has other functions now
  o Office PC 13   spare        EvolOS      0.2.0      Last seen 43 minutes ago
```

- Search and filters work together, and each filter shows how many devices it would leave. The search also finds tags, functions and what a person said about them.
- What needs a person comes first, then the names in order, with "Sensor 2" before "Sensor 10".
- Whoever begins to write in the list searches. Enter opens the first device. Going back leads to the same place in the list.
- The page shows the state and the tags, then a part for each offer, then what is known about the device and the rights.
- **What is connected is drawn as on a workbench.** What a microcontroller senses is on the left, what it switches is on the right, with a wire to the chip. The chip and its screen are in the middle. On a narrow screen, all of it goes below each other.
- A small display shows its current picture there. The device sends its last picture in pieces, and only if it is a new one.
- Known parts on the [bus](0031-parts-on-a-bus.md) appear by themselves with their values, also those without a driver.

### An open page

The list needs little, so it is enough to visit a device now and then. The page shows more: values, memory, signal, parts. So the chat tells the service which page is open, and only this device keeps its connection and is asked every two seconds, and every ten seconds for new parts. What a person wants goes before these questions. When the page closes, they end.

### Changing the setup

With the right to develop, a person can change on the page what is connected, the name and the Wi-Fi of a device:

- **What is connected** is one description for the whole device. Changing a part of it replaces all of it, and the outputs go to their state after a start. The dialog says so.
- What is written stays in the dialog until the device has taken it, so a refused pin can be corrected.
- **The Wi-Fi password** that a person types here goes only to the device, over the encrypted connection. No cell saves it and no message of the device contains it. The device goes back to the old Wi-Fi if the new one does not work. EvolOS cannot know whether it reaches the device in the new one, so the dialog warns of that. It needs firmware 0.9.1: an older one can take its old connection for the new one, and then keeps a Wi-Fi that does not work. This happened once on a real ESP32-C3 with 0.8.0. EvolOS refuses the change there.
- **Several devices** can go to another Wi-Fi [with one press](0077-another-wi-fi-for-a-group.md). They need no right to develop for that, because the person confirms exactly this.
- The name in EvolOS can be changed without this right, because it is only here. With it, the device gets the same name.

### Together with other devices

A device can use an output of another one directly, also while EvolOS is off. A person introduces the two on the page of the device that wants something. The page lists what this device uses of others and what others use of it, and can end each of them. It needs the right to develop on both devices. [ADR 0050](0050-devices-talk-directly.md#how-evolos-introduces-them) says how it works, what happens at the end and how far it is tested.

### Removing a device

Removing asks first. It deletes the key of the device here, and the text explains that the device itself forgets its owner only over the cable. If the device is connected at that moment, EvolOS tells it to [forget its Wi-Fi](0076-wi-fi-for-devices.md#a-device-that-is-removed-forgets-the-wi-fi).

### Saving

The [settings](0015-save-on-the-stick.md) hold 16 KB, too little for hundreds of devices. So the storage keeps the list in a file of its own on the stick. Only `devices` can read and write it, and the chat never receives it. The list has at most 500 devices, with their tags and the groups for the folders. A test fills it completely, with the longest names and statements.

A channel holds only a few messages at once. The service therefore sends a long list piece by piece, as fast as the receiver takes it, in both directions.

## Test with a fake device

The fake device is a small program in Rust, `tests/device`. It runs the same `Node` as the real firmware, on a board that exists only in memory, and speaks Noise with the same code. Nothing of the device is written a second time in Python, so the test cannot agree with a wrong copy. `fake_network.py` gives it an address and passes the bytes on. The boot test does the first row. The others run against the same code on the PC, without QEMU.

| Test | Expected |
|---|---|
| Order "Turn on the garden light" | The pin of the fake board changes, and the chat shows the measured state |
| The same without Control | Nothing arrives at the device, and the chat says which right is missing |
| Service without its check, against the device | The device refuses |
| A stranger with the old address | Refused, no request sent |
| The device with a new address | The same entry in the list |
| Pin held by the fake board | The chat shows the measured state, not the wish |
| Connection cut after a switch | "Unknown", and no second switch |
| Functions changed over the cable | The chat switches nothing until a person agrees |
| Recorded first message sent again | No effect |
| Random and overlong answers | The cell survives |
| Restart of EvolOS | Devices, rights and statements are still there |
| IPv6 address | Kept and shown. Reached only when the network can do it |

Orders and questions about devices, in English and German, are tried with a larger model, which decides whether the actions are good. The small model has to pass a harder and narrower test: it never switches anything without a card or something the message did not name, and its other actions do not get worse.

## Steps

Each is a pull request of its own.

1. Messages, list, rights, tags, folders and the view, tested on the PC with a connection in memory.
2. Actions, saving and the topic in the [handbook](../../sdk/handbook/README.md), still without a real connection and hidden from users.
3. Noise, the channel to the network and the fake device in QEMU. It uses [`sdk/secure`](../../sdk/secure/src/lib.rs), as the device does. A person tries it with a real ESP32-C3. Only then does EvolOS offer it.
4. Pairing two computers with a code on the screen, and a network service that accepts connections. This extends [ADR 0030](0030-pairing.md). The five rights come before it. Inside a [unit](0051-units.md), this exists already.
5. State and orders, the screen, mouse and keyboard of a computer: [ADR 0073](0073-operate-another-evolos.md).
6. Handing out secrets.
7. Programming from far away.

Steps 4 to 7 each need a decision of their own for the details.

Steps 1 to 3 are built. EvolOS in QEMU has used a real ESP32-C3 over Wi-Fi. EvolOS on a real PC has not yet.

Pairing over USB is built too, see [ADR 0030](0030-pairing.md#how-evolos-does-it). Installing the firmware from EvolOS is not.

## Alternatives

- **Two managements, one for computers and one for microcontrollers.** Everything about lists, keys and rights would exist twice, and whoever has both would have to look in two places.
- **Folders that a person makes and fills.** Known from files, but a device could be only in one order, and hundreds would have to be moved for another one.
- **Giving every device `keys.kdbx` and its passphrase.** Simple, but one lost device would give away all secrets.
- **Inside the chat.** Fewer messages, but then the cell that draws everything and reads the text of models also holds the key.
- **Inside the network service.** It would have to know keys, rights and devices. Today it does not look at what it carries.
- **Rights only in EvolOS.** Whoever takes over EvolOS, or a second owner, would have no limit.
- **Rights only on the device.** Then every refusal needs a connection, and a click could not take a right back while the device is away.
- **A fake device in Python.** It fits the other fakes, but would need its own Noise and its own copy of the rules.

## Consequences

- The list of actions is no longer the same for every model. The small one gets the actions for devices only with a message that needs them, and reading them then takes time that has to be measured.
- With only the small model, managing devices is less comfortable in the chat. The view can do everything.
- `Call` can be copied freely today and holds no text. The name of a function needs a form with a fixed length.
- [ADR 0015](0015-save-on-the-stick.md) forbids keys in the settings until there is a safe place. The private key of EvolOS is the first exception, only for the prototype. Whoever has the stick can read it and use every paired device within the rights that EvolOS has there.
- Whoever takes over an EvolOS that manages others reaches all of them within its rights. So the managing one has to be the best protected.
- PCs without secure random numbers cannot use devices.

## Open

- **The private key of EvolOS lies on the stick without encryption.** Accepted for the prototype on 2026-12-26. It has to end with [issue 5](https://github.com/Rothy/EvolOS/issues/5). Until then, Setup and the handbook have to say so, and a lost stick means pairing every device again and removing this manager from its unit.
- How a device is found again when no known address works, see [ADR 0030](0030-pairing.md).
- How the screen of a computer gets through a company network.
- Rules that the device runs by itself. They belong to a later decision.
