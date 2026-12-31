# ADR 0076: EvolOS gives devices their Wi-Fi from the file of keys

- **Status:** Accepted by the maintainer on 2026-12-31. What they decided before, on 2026-12-29 and 2026-12-30, is marked
- **Date:** 2026-12-30

## Context

A person who plugged in a sensor had to type the password of the Wi-Fi, although EvolOS has it in the [file of keys](0070-keys-at-the-start.md). A new router or a new password meant typing it again for each device.

**Decided by the maintainer on 2026-12-29:** "Können wir bis auf weiteres einfach den WLAN key auch im Keys file speichern und es für Units/Groups setzen? Standard ist alle, aber ich kann je Unit ein anderen Wifi mit anderem Key hinterlegen. Und der Device manager darf das dann remote verteilen?"

Translated: until further notice, can we simply save the key of the Wi-Fi in the file of keys as well, and set it for units or groups? The default is all of them, but I can give each unit another Wi-Fi with another key. And the device manager may then hand it on remotely?

From this and from [issue 101](https://github.com/Rothy/EvolOS/issues/101), these are the decisions:

- `keys.kdbx` is the only place for the passwords of Wi-Fi networks on a PC.
- One Wi-Fi counts for all devices, and a group can have another one.
- The management of devices hands a password on, after one yes and without typing.
- No log, no view, no model and no Automation gets a password.
- Somebody without technical knowledge has to be able to use it.
- After a restart that was ordered from far away, a PC may keep its own password readable for one start. [ADR 0073](0073-operate-another-evolos.md#back-into-the-wi-fi) describes that. Devices never get anything from there.

**Decided by the maintainer on 2026-12-30,** with "ja" to two questions:

- The cell `devices` may see the password of a Wi-Fi [for a moment](#the-cell-devices-sees-the-password-for-a-moment).
- The firmware of devices is to remember two Wi-Fi networks, and to go back to the old one by itself if the new one does not work or EvolOS does not confirm it. [ADR 0081](0081-two-networks-on-a-device.md) describes it.

This decision is about the first part, a device at the cable. [ADR 0077](0077-another-wi-fi-for-a-group.md) is about groups and about moving devices over the network.

## Decision

The maintainer accepted all of this on 2026-12-31. What they decided themselves before is marked above.

### EvolOS asks the device before it asks the person

As soon as a device with EvolOS Embedded is plugged in, the cell `devices` has a short talk with it over the cable: which key it has, what is connected, what that measures, and in which Wi-Fi it is. Nothing on the device changes. The chat hears the result and can ask one simple question, for example whether this thermometer should be used.

- **A yes counts only for what was shown.** Each result has a number, and the yes carries it. If the device says something else by then, nothing happens. If another device answers at the port, it gets nothing, and the talk begins anew.
- **The yes also accepts the functions that were shown, if the device only measures.** Whoever has an output still [confirms](0027-device-management.md#what-the-device-says-and-what-a-person-says) it on its page.
- What a device says is a claim. It can name the key of a device in the list without having it. So `Met` says that a device is probably known, and the list changes only through pairing.

### The password takes the shortest way

1. The chat tells `keys` that devices may have a network, and then tells `devices` the name of the network. It never gets a password from `keys`.
2. `devices` asks the device for its key once more, and then asks `keys` for the password of this one network. `keys` gives it only if a person let devices have this network since the start of EvolOS.
3. `devices` sends the password to the device over the cable and forgets it at once.
4. When the device is in the network, `devices` tells `keys` that the password works. Only then does `keys` save one that was typed for devices.
5. When the device says that the Wi-Fi did not take the password, `devices` tells `keys` as well. `keys` then forgets exactly this one if it was typed and not yet saved. Otherwise a mistyped password would hide the right one from the file until EvolOS starts again. The file never changes because of that.

A card can go while a person types a password into it: the device is pulled out, it says something new, or a cell starts again. After that, letters count nowhere until the person clicks or pauses for three seconds. Otherwise the rest of the password would end up in the conversation, and Enter would give it to a model.

`devices` has at most one password at a time, for one device. It overwrites it as soon as it was sent. The same happens if the person stops, the cable is pulled, the time is over or anything else ends the pairing. The request with the password is sent once. If the answer gets lost, `devices` asks the device for its network instead of sending the password again.

### The cell `devices` sees the password for a moment

[ADR 0027](0027-device-management.md#secrets) planned that `keys` encrypts each secret for the key of the device, so that `devices` sees only encrypted bytes. **For Wi-Fi passwords, this is not so.** The firmware takes a readable password, and `devices` is the end of both ways to a device, the cable and the encrypted connection. It already saw each password that a person typed for a device.

The maintainer accepted this on 2026-12-30, because the damage hardly grows: `devices` signs the firmware of its devices, so whoever takes it over can get the password from them. To change it, the firmware would have to open a secret that only it can read.

### A device cannot say yes by itself

One gadget can be a serial port and a keyboard at the same time, and EvolOS cannot tell who pressed a key. So the USB driver reports a keyboard or a mouse at the same port of the PC. From then on, `devices` gives nothing from the file of keys to a device there until it is unplugged. If the report comes while `keys` is asked, the password is not sent. Because a report can wait behind others, `devices` sends a password from the file only after the driver said nothing for 0.1 seconds. A person can still type a password, because a gadget does not know it. That one goes only to the device and is not saved.

On some PCs and docks, several sockets are one port for this rule. Another socket helps there.

### A card says what is true now

- **It proposes the Wi-Fi of the PC.** While the PC still joins, the name is there, but the button waits until it worked. If the PC changes to another one before a person chose, the card follows.
- **It does not give a Wi-Fi that had only WPA3 to a device,** because devices need WPA2. The chat remembers such names after the PC left the network, until EvolOS starts again.
- **It closes when the device is reached again,** and says that it needs power if the cable is gone right after pairing.
- **After pairing, EvolOS talks to the device once more.** It can be in a guest Wi-Fi where this PC does not reach it. Then the card and the list offer another one.
- **The list of devices opens the same card.** It has a dialog of its own only for a device that told nothing, for example because of old firmware.

### A known device gets only its Wi-Fi

After a new router or a new password, a person plugs in the device. It joins the new Wi-Fi, and its name, its rights and its place in the list stay as they are. This way does not add addresses to the list, because a prepared board could claim to be a known device. The device tells its new address itself, over the encrypted connection.

### A device that is removed forgets the Wi-Fi

If a person removes a device and it is connected at that moment, `devices` tells it to leave its Wi-Fi. It waits up to six seconds for the answer and then ends the connection. The answer often gets lost, because the device leaves the network that carries it. A device that is not connected keeps the password, see the limits.

Only six devices have a connection at the same time, and EvolOS visits the others in turn. If one of them is removed between two visits, it gets one more, and there it is told to leave. EvolOS tries that for two minutes. If it does not work, a hint names the device and says that it still knows the password.

### Old firmware

Firmware before 0.9.1 can say that it joined a network although it did not, and then it saves a wrong password. This happens only if it is in another network at that moment. So `devices` first asks where such a device is. If it is already in the wanted network, it stays there and needs no password. If it is in another one, `devices` refuses and says that newer firmware is needed. If it is in none, it joins as usual.

### Times

| What | At most | Reason |
|---|---|---|
| The talk waits for a device that makes its key or joins | 35 seconds | After a start, both take a while |
| The answer of `keys` | 45 seconds | It does nothing else while it opens its file |
| Trying another Wi-Fi | 200 seconds | A device that fails can need 189 seconds to say so |
| Every other step | As before | |

## Limits

- **A cell `devices` that somebody took over** gets the password of each network that a person let devices have since the start. It gets no other one and no list of names.
- **A chat that somebody took over** can say yes in place of the person. It can give a Wi-Fi of the open file to a board that is plugged in. No message brings it a password from the file.
- **A strange keyboard at another port of the PC** can press everything that a person can press, also this yes. EvolOS has [no lock](0070-keys-at-the-start.md).
- **A prepared board that gets a yes has the password.** The question to the person has to say that the device keeps it. Whoever holds a device can read its password.
- **If an access point offers WPA2 beside WPA3, devices use WPA2.** Whoever records that can try passwords at leisure.
- **Copies in messages remain in memory.** The place where `devices` keeps the password is overwritten. The message from `keys`, the one to the USB driver and what these cells copied on the way are not.
- **A device that was away when it was removed keeps the password.** Only the cable, or a new password for the Wi-Fi, helps then.
- **Nothing proves that a removed device forgot the password.** Its answer often gets lost, and then EvolOS says nothing. The last visit to a device without a connection is only in memory. If the PC or the cell `devices` stops within these two minutes, the device keeps the password and no hint comes.
- **The list can say "connected" for a while after a device lost its power.** Until it notices, no card asks for a new Wi-Fi.
- **EvolOS knows only the Wi-Fi of the PC.** A network that this PC has not joined since the start is not known as one with only WPA3. The device finds out by itself, and that takes up to 200 seconds.
- **The keyboard rule depends on the driver.** A keyboard that appears only after the password was sent comes too late to matter, and one that hides at another port is not found. A serial port on the fast lanes of USB 3 is not used at all, because nothing could tell which keyboard is at the same plug. The ports that EvolOS knows are slower.

## Tested

On a PC, with the code of the real firmware on a board in memory: the talk, each way to a password, each end of a pairing, and the cell `devices` as a whole with a USB driver and a cell `keys` played by the test. These tests search the log, the saved list and all messages to the chat for the password.

[All parts together](../../tests/arriving) run on a PC as well: the chat and the cells `devices`, `keys`, `wifi` and `automate`, with the channels from the list of the manager. Played there are the drivers, the stick, the access point and the person. These tests plug in a device and follow it until EvolOS asks what it is for. The PC is in the Wi-Fi of the played access point at that time. The tests pull the device out at every moment on the way, and plug it in again. They also follow each password and each name of a network through every message between the cells.

Not tested: a real device, a real USB port and a real Wi-Fi card. The [scenes in QEMU](../../tests/qemu/arriving.py) passed on 2026-12-31. The device there is a program that runs the code of the firmware, at a USB port that QEMU plays.

## Another Wi-Fi for a group

How a group gets another Wi-Fi, and how devices move there over the network, is in [ADR 0077](0077-another-wi-fi-for-a-group.md).

## Not built

- Using the two networks that [newer firmware](0081-two-networks-on-a-device.md) remembers. The maintainer decided it as a goal.

## Alternatives

- **Encrypt the password for the device in `keys`.** Better, and still the goal for other secrets. It needs firmware that can open it, and devices in use do not have that.
- **Keep the password in the list of devices.** Then a device could get it while the file of keys is closed. But it would be readable on the stick and in the copy for each manager.
- **Give the password to the chat, and let it pair as before.** Fewer messages, but the chat reads what models and devices write, and it should not hold a password that nobody typed there.
- **Ask for the password each time.** Nothing new to protect, but the maintainer decided that nobody should have to type it.
- **Pair at once, without a yes.** A prepared board would only have to be plugged in.

## Consequences

- With an open file of keys, a sensor needs one click and no typing.
- `keys` hands out a password to another cell than `wifi` for the first time.
- After EvolOS found EvolOS Embedded at a port, it opens this port once more by itself. Some boards with a separate chip for USB start again then. EvolOS still never opens a port with an [unknown machine](0032-devices-over-usb.md) by itself.
- Whatever a person does with the device at this port goes before a talk. It ends for them and begins anew afterwards.
