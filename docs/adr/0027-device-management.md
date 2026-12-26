# ADR 0027: One service manages the paired devices

- **Status:** Proposed
- **Date:** 2026-12-26

## Context

EvolOS should manage other devices: know which ones belong to it, show them, and read and switch what is connected, by a button or by an order in the chat ([issue 10](https://github.com/Rothy/EvolOS/issues/10)). [Pairing](0026-pairing.md) decides how both sides know each other. This decision is about the side of EvolOS.

Two things shape it:

- **There can be hundreds of devices.** Finding one is the main task, not controlling a home. Rules, rooms and scenes are not part of it.
- **A device can be small or a computer.** Today, only devices with [EvolOS Embedded](0025-evolos-embedded.md) can be paired. The messages and the view also know the type EvolOS, so that other computers fit in later. How they are paired and what can be done there needs a decision of its own.

The list, the rights and the rules for each wish exist in [`services/devices`](../../services/devices/src/lib.rs), the view in [`views/devices`](../../views/devices/src/lib.rs). Both are tested on a PC. Nothing starts them yet, so EvolOS reaches no device. The device already answers its owners over the network.

## Decision

### A cell of its own

The new cell `devices` in `services/devices` keeps the list, holds the connections and checks every request. It gets no right from the manager, only four channels:

```text
    chat ---- devices ---- network ---- device
                 |
              storage
```

| Channel | Content |
|---|---|
| `Devices`, with the chat | Requests of the user, and what the list shows |
| `DeviceConnections`, with the network | Open, send and close, like the connections of the picker |
| `DeviceMemory`, with the storage | What has to survive a restart |
| Manager | As for every cell |

It alone holds the private key of EvolOS and speaks Noise. The chat never sees the key, and the network sees only encrypted bytes.

The network connects this cell only to the home network and only to the port of EvolOS Embedded. So a flaw in it leads neither into the internet nor to other servers at home. The picker cannot reach devices.

The device listens with TCP on port 48630 and holds two connections. Connecting and the first request together may take five seconds, so the service asks at once. The device ends a connection after 30 seconds without a message, so the service asks for the state before that. The first packets after a device joined its Wi-Fi can get lost, so one failed try means nothing.

The network service holds eight connections for everything, so EvolOS cannot stay connected to hundreds of devices. The service visits them in turn with a few connections, asks for the state and ends the connection. A device that a person or the chat uses goes first, and the one with the open page stays connected. "Connected" in the list therefore means that the last visit worked.

### The key is the identity, an address is only a hint

- A device is found in the list by its public key. Name, network, address and the number from the factory can all change or be copied.
- An address is an `IpAddr` with a port, never four bytes. The list keeps the last few that worked, of both kinds, and tries them in turn.
- Whoever answers there without the right key is a stranger. EvolOS sends no request and shows "Another device answers at this address". The entry stays.
- A new address needs no consent, because it gives nobody access.

The network service speaks only IPv4 today. Until it learns IPv6, it refuses such an address with a reason of its own, and the view says so. The messages between the cells do not change then. For IPv6, "at home" cannot be read from the address alone, so the network decides it by its own prefixes. An address that is valid only on one link also needs its network card, which the network adds.

### What the device says and what a person says

Both are kept and shown apart:

| From the device | From a person |
|---|---|
| Chip, firmware, last start, functions with their pins, measured state | Name of the device, what is connected, whether it can do harm |

"Last contact" is counted since the start of EvolOS. After a restart, it says "Not since EvolOS started" until the device answers.

The service asks for the functions after each connection and again right before each reading, switching and describing. If they differ from what a person last confirmed, for example because somebody used the cable, the view shows the difference, and nothing more is done on this device until a person confirms it. Otherwise "garden light" could suddenly be the heater.

What a device sends is data. Texts have a fixed length and only the characters that names may have. The model gets the names of functions and measured states, no other text of the device.

### Three rights for each device

| Right | Allows |
|---|---|
| Observe | Reading the state of functions and of its network |
| Control | Switching |
| Develop | Describing what is connected, changing its name and network, later firmware |

- None includes another. Whoever has only Control can switch and sees the state in the answer, but reads nothing else.
- Every owner may ask what the device is and which functions it has. Without that, EvolOS could not notice that a function changed.
- Describing needs Develop, because a wrong description can switch on a motor or a heater.
- **They are checked twice.** The service refuses before it sends anything, and the device refuses by its own list of owners. The device sets the limit: EvolOS can use less than that, but gets more only over the cable.
- **Only a person gives them,** with a click in the view. No action for it exists, so no model can even ask. An order such as "allow switching" opens the view.
- After pairing, only Observe is on.

### Actions for the chat

**A larger model is the normal case, the small one on this PC the exception.** The actions are made for a model that understands them. The small one gets only what fixed rules can hold.

Four new entries in the [list of actions](0013-one-list-of-actions.md). A button in the view leads to the same call.

| Action | Values | Right | Asks |
|---|---|---|---|
| `show_devices` | Words to search for and a filter, both optional | None | Never |
| `read_device` | Function | Observe | Never |
| `switch_device` | Function, on or off | Control | See below |
| `describe_device` | Function, pin, input or output | Develop | Always |

- The function is a name that a person gave, such as "garden light". The user must have written it, and it must exist. If several devices have it, a card asks which one.
- Only `describe_device` knows a pin, and its number must come from the user. The card shows the whole description, because the device replaces it as a whole.
- **Switching asks unless a person said that the function is harmless** and named it in the order. Without this statement, or if it can do harm, a card asks each time. For something that can do harm, the button in the view asks too.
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

### The view

`views/devices` runs in the cell of the chat, like Setup. It opens by an order and from Setup. It has two parts: a list to find a device, and a page for each device.

```text
  Devices
  [ Search by name, type or version                                   ]
  [ All 312 | Needs you 1 | Connected 287 | Not reached 25 ]   [ Every type | EvolOS | Embedded ]

    Name               Type        Version    State
  o Balcony            Embedded    0.2.0      Has other functions now
  o Gate sensor 1      Embedded    0.2.0      Connected
  o Office PC 13       EvolOS      0.2.0      Last seen 43 minutes ago
```

- Search and filters work together, and each filter shows how many devices it would leave. The search also finds functions and what a person said about them.
- What needs a person comes first, then the names in order, with "Sensor 2" before "Sensor 10".
- Whoever begins to write in the list searches. Enter opens the first device. Going back leads to the same place in the list.
- The page shows the state, type, version, last contact and address, then the rights. For a device with EvolOS Embedded, it also shows what is connected, with a button for each output.

Removing asks first. It deletes the key of the device here, and the text explains that the device itself forgets its owner only over the cable.

### Saving

The [settings](0015-save-on-the-stick.md) hold 16 KB, too little for hundreds of devices. So the storage keeps the list in a file of its own on the stick. Only `devices` can read and write it, and the chat never receives it. The list has at most 500 devices. A test fills it completely, with the longest names and statements.

A channel holds only a few messages at once. The service therefore sends a long list piece by piece, as fast as the receiver takes it, in both directions.

## Test with a fake device

The fake device is a small program in Rust, `tests/device`. It runs the same `Node` as the real firmware, on a board that exists only in memory, and speaks Noise with the same code. Nothing of the device is written a second time in Python, so the test cannot agree with a wrong copy. `fake_network.py` gives it an address and passes the bytes on.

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

1. Messages, list and rights in the service, tested on the PC with a connection in memory. Needs nothing from the firmware.
2. Actions, view, saving and the topic in the [handbook](../../sdk/handbook/README.md), still without a real connection and hidden from users.
3. Noise, the channel to the network and the fake device in QEMU. It uses [`sdk/secure`](../../sdk/secure/src/lib.rs), as the device does.
4. A person tries it with a real ESP32-C3. Only then does EvolOS offer it.

Until EvolOS can speak USB serial, the keys travel by hand, as [ADR 0026](0026-pairing.md) describes.

## Alternatives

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
- PCs without secure random numbers cannot use devices.

## Open

- **The private key of EvolOS lies on the stick without encryption.** Accepted for the prototype on 2026-12-26. It has to end with [issue 5](https://github.com/Rothy/EvolOS/issues/5). Until then, Setup and the handbook have to say so, and a lost stick means pairing every device again.
- How a device is found again when no known address works, see [ADR 0026](0026-pairing.md).
- Rules that the device runs by itself. They belong to a later decision.
