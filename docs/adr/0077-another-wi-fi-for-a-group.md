# ADR 0077: How a group of devices gets another Wi-Fi

- **Status:** Accepted by the maintainer on 2026-12-31. What they decided before, on 2026-12-29 and 2026-12-30, is marked
- **Date:** 2026-12-30

## Context

With a new router, somebody with 40 devices had to go to each of them, or change each one on its page. [ADR 0076](0076-wi-fi-for-devices.md) lets EvolOS take the password for a device at the cable from the [file of keys](0070-keys-at-the-start.md). It left open how a group gets another Wi-Fi, and how devices move there over the network.

The firmware sets the limits. A device that is told to join tries the new Wi-Fi. If it gets no address there, it goes back to the old one by itself. If it gets one, it saves the new Wi-Fi, also if EvolOS does not reach it there. So one mistake could make all devices unreachable at once.

**Decided by the maintainer on 2026-12-29,** quoted in full in [ADR 0076](0076-wi-fi-for-devices.md#context): one Wi-Fi counts for all devices, a group can have another one, and the management of devices may hand on the password remotely.

**Decided by the maintainer on 2026-12-30,** with "ja passt" (translated: "yes, that fits") to a page of this form:

> Wi-Fi of your devices
> All devices: Home. 37 of 40 are in it. [Change] [Move the other 3]
> Room: Garage: Garage. 3 of 3 are in it. [Change] [Remove]
> [Another Wi-Fi for a group]

The same answer covers these points:

- A group is a tag, such as a room.
- One device goes first. The others follow only when EvolOS reaches it in the new Wi-Fi.
- A move that a person confirmed may change the Wi-Fi also of devices where "Change the setup" is off. It may change only the Wi-Fi.

Also on 2026-12-30, with "ja" ("yes"): the cell `devices` may see the password for a moment, and later firmware is to remember two Wi-Fi networks and go back by itself. The first is in [ADR 0076](0076-wi-fi-for-devices.md#the-cell-devices-sees-the-password-for-a-moment), the second in [ADR 0081](0081-two-networks-on-a-device.md).

## Decision

The maintainer accepted all of this on 2026-12-31. What they decided themselves before is marked above.

### A rule says what should be, and moves nothing

A rule is a place and the name of a Wi-Fi. The place is a tag, or all devices. There are at most 16 rules, one for each place.

- **The innermost group counts.** If several rules fit a device, the one for the innermost [folder](0027-device-management.md) goes first, then the outer folders, then other tags in the order of the alphabet, and the rule for all comes last. The service and the page ask the same function, so they never disagree.
- **Only a press moves devices.** No rule, tag, folder, restart or list from another manager leads to a password.
- The rules are in the list of devices, so all managers of a [unit](0051-units.md) have them. The list never has a password, a move or the agreement of a person.
- The list gets version 7 only while there is a rule. Without one, it stays as it was, and an older EvolOS can read it. Each rule can be removed, also the one for all devices.
- **Everything in the name of a rule can be seen.** EvolOS refuses letters without a picture, letters that turn the direction of a text, spaces at the start or the end and two spaces in a row, also in a list from another manager. A picture that no font of EvolOS has is a box in the name. Otherwise a rule could look like one that a person knows.
- If the rule for all devices proposes another Wi-Fi than the one of this computer, the card for a device at the cable names both and leads to the page. After a new router, the rule can still be the old one.

### A press names the devices

The dialog shows devices, and the yes carries exactly these. A device that comes later is not part of it. If another rule counts for a device before it is told, or none, the move leaves it out, also while it waits for a device that is switched off.

The move is only in the memory of the cell `devices` on this PC. After a restart, nothing goes on. The page then says who is missing and whom nobody has heard from, and a person can press again as soon as EvolOS reaches one of them. If another manager takes over, the move is over as well.

If a rule goes, the dialog before it says which Wi-Fi counts for these devices then, because that can be the one of another group. It also names a device that was told already, because nobody calls it back.

### One device at a time

1. EvolOS waits until the device has a connection and has said on it which firmware it runs and in which Wi-Fi it is. A device that is there already is not told anything.
2. It asks `keys` for the password. `keys` gives it only if a person let devices have this network since it started.
3. It sends the request once, over the encrypted connection, and overwrites the password.
4. It ends the connection and looks for the device anew. Only what the device says on a new connection counts, because it can have the same address in both networks.

**An answer that never comes is the normal case,** because the device leaves the network that carries it. EvolOS never sends the request again for that reason. Only if the device comes back in the old Wi-Fi without saying why, for example because it lost power, it is told a second time. After that, EvolOS says that it does not know why.

For the first device, EvolOS prefers one that it reaches over an address of IPv6 that stays the same in each network. That way it can find it again.

### When it stops

| What happens | What follows |
|---|---|
| The first device goes back, is not reached for 8 minutes or does not say why it stayed | Nobody else is told |
| A later one goes back | The others go on |
| A later one says that the password is wrong | It stops, because somebody could have changed the password meanwhile |
| A second device is not reached any more | It stops |
| `keys` does not give the password, or says nothing for 45 seconds | It stops, and the device was not told |
| A person takes care of a device that was told, before EvolOS reached it: gives it a Wi-Fi over the cable or on its page, or removes it | It counts as one that is not reached. If it is the first one, nobody else is told, otherwise it stops at the second one |
| A person presses stop | Nobody else is told. The device that was told can still go, and the page says what became of it |

"First" means the first device that was told. It counts as proof only if EvolOS reached it in the new Wi-Fi in this move. A device that was there before proves nothing, because it says nothing about the password in the file.

**Each yes needs a first one of its own.** A move waits for devices that are switched off, so a person can add devices to it days later. What was proven for the first yes can be wrong by then, and the password can be a new one.

**A lost device keeps nobody waiting.** If a person agrees once more, the page still says that EvolOS has not reached it, and it still counts as lost. If it comes back to its old Wi-Fi while that move goes on, it has its turn. If the move is over, the page offers to move it.

What went wrong with a device is forgotten as soon as another Wi-Fi counts for it, because it has not tried that one.

Eight minutes are enough for a device that needs 189 seconds to give up and then some time to find the old Wi-Fi. They do not pass while EvolOS itself has no network.

A device that is switched off waits for its turn until it is back, or until the move is over.

### New firmware and a move take turns

A device that starts anew in the middle of a move would forget it, and EvolOS could not tell what went wrong. So a move waits for a device that gets new firmware or starts with it, also after a restart of EvolOS. New firmware waits for the device whose turn it is. If a person wants it, it can come between two devices. Automatic firmware waits until no device can move.

### What a person does at the device goes first

If a person plugs in the device and pairs it, or gives it a Wi-Fi on its page, its turn is over. Otherwise the move would undo what the person has just done. If the device was told already, nobody has seen it in the new Wi-Fi, so it counts as lost for the move.

### Who can be told

- **Firmware 0.9.1 or newer.** An older one can save a Wi-Fi in which it never was, see [ADR 0076](0076-wi-fi-for-devices.md#old-firmware).
- **A device that EvolOS may look at.** Without that, nobody could see where it is afterwards.

The page names the others, and they hold up nobody.

## Limits

- **Firmware 0.9.x keeps a Wi-Fi in which EvolOS does not reach it,** for example one for guests. Then only the cable helps. Because one device goes first, this happens to one device, and later to two at most. The dialog says so.
- **Older firmware cannot move.** It needs [new firmware](0055-firmware-from-evolos.md) or the cable first. If EvolOS does not reach such a device any more, only the cable is left, and the page says so.
- **An older manager cannot read version 7 of the list.** While there is a rule, it gets no new copy of the list. A new version of EvolOS there helps, or removing all rules.
- **A name does not say which device it is.** Whoever can change the list on another manager can put the key of their own board under a name that a person knows. The dialog shows this name, and one press sends the password to that board. Reading does not help against it. Before there were moves, such a board had to be at the cable. EvolOS could remember on each computer which keys it paired itself and name the others apart, but it does not do that yet. Until then, only let computers into a unit that you trust with your Wi-Fi.
- **Letters of different alphabets can look the same,** and EvolOS shows a box for each letter that it cannot draw. So a rule from another manager can still look like a known one. If EvolOS asks for a password that it should know, something is wrong.
- **A network whose name has something invisible cannot be in a rule,** for example some pictures as letters, or one with a tone of skin. The card at the cable can still give it to a device.
- **What the first one proved counts for the other devices of the same yes, however long they are switched off.** If the Wi-Fi changes meanwhile, up to two of them can get lost.
- **A manager that was removed still knows the passwords** in its own file of keys. Only a new password for the Wi-Fi shuts it out.
- **There is no new password for the same name yet.** A device that is in a Wi-Fi with this name counts as moved. Until later firmware can do it, the cable helps, or giving the new router the old name and password.
- **A device can lie about where it is.** A prepared one can say that it joined and so let the others follow. They still go back by themselves if they get no address there.
- **A cell `devices` or a chat that somebody took over** can do what [ADR 0076](0076-wi-fi-for-devices.md#limits) says, now also without a cable. `keys` lets devices have a network. It does not know which ones.
- **A device that was told before a restart still goes.** EvolOS no longer says that it tries, only later where it is.
- **It takes time.** Devices move one after the other, and one that fails takes minutes.

## Tested

The service `devices`, on a PC, with the code of the real firmware on boards in memory and the real encryption. The radio and the cell `keys` were played by the tests:

- Up to 30 devices move. The first or a later one goes back, is out of reach, starts anew or refuses, and each end of a move is reached.
- EvolOS starts again at each second of a move. Nobody is told after that without a press.
- A list from another manager leads to no question for a password. A manager that takes over ends the move, at each second of it.
- A person takes the first or a later device in the middle of its turn, in three ways. A second yes comes an hour after the first, or while a device is lost. A rule or a tag goes while the move waits.
- New firmware and a move, one begun at different moments of the other, never overlap.
- The cell as a whole pairs one device and moves another one with the same password. The tests look for this password in all messages to the chat, in the log, in the saved list and in the copy for other managers.

[All parts together](../../tests/arriving) run on a PC as well: the chat with the page and the cells `devices`, `keys`, `wifi` and `automate`, with up to five devices that run the code of the real firmware. A person opens the page there, chooses the Wi-Fi and reads the names before the yes. Played are the drivers, the stick, the access points and the person:

- A rule for all, and another Wi-Fi for a group of three, from the file of keys and typed. A device outside of the group is told nothing. A new device at the cable gets the Wi-Fi of the rule, and a tag that is set later only asks.
- The first device does not find the Wi-Fi, gets a mistyped password or is not reached. The password changes in the middle, two devices are away, one has old firmware, a person presses stop. A device that nobody reaches any more comes back with the cable.
- The person gets the first device back with the cable before EvolOS gave it up. The old router is gone and nobody was heard from. The password at the router changes. After a stop, a new move waits for the device of the old one, but the next move does not wait for a lost one. The rule goes while the move waits for a device without power, or while one is on its way.
- The router is a new one, and the person brings the devices to the cable, one after the other, also after a restart. One of them is pulled out again.
- The power goes, or the cell `keys` crashes, at each half second of a move. No device gets lost, nobody else is told, and one more press moves the rest.
- A second computer of the unit with the same file of keys sees the rules and moves nothing, also after it took over, until somebody presses there. If the devices go there in the middle of a move and come back, a press goes on. Somebody who operates this computer from another one can do everything on the page, but a click for what they have not seen yet does nothing. That session itself is played.
- The tests look for each password and each name of a network in all messages between the cells, in the log, on both sticks, in the copy for the other manager and in what a model learns when a person asks about the open page. Only the names in the rules are on the stick.

Not tested: a real device, a real Wi-Fi and a real PC. The [scenes in QEMU](../../tests/qemu/device_wifi.py) passed on 2026-12-31. The devices and the network are played there.

## Not built

- Using [firmware 0.10.0](0081-two-networks-on-a-device.md), which remembers two networks and stays in a new one only once EvolOS confirmed it. The place that tells a device to change and the one that judges the result are small and [apart from the rest](../../services/devices/src/device/moving.rs), so that they can be exchanged.
- A new password for a Wi-Fi that keeps its name.
- Handing passwords from one manager to another. So only the one that keeps the list of devices can move them, or give one another Wi-Fi on its page. On each of the others, a person can [change the rules and stop a move](0051-units.md#what-is-built-of-this), see how far it is, and give a device its Wi-Fi over the cable.

## Alternatives

- **All devices at once.** Faster, but a wrong password or a network for guests would hit all of them.
- **Move by itself as soon as a rule or a tag changes.** Fewer presses, but then a list from another manager, or a tag from a model, could give away a password.
- **Save the move and go on after a restart.** Then the agreement would be on the stick and in the copy for other managers, and whoever can write there could name a device of their own.
- **Agree to a number of devices instead of their names.** Shorter messages, but between the dialog and the yes, one device could take the place of another one.
- **Tell a device again if its answer does not come.** The answer nearly always gets lost, so each device would be told twice.

## Consequences

- After a new router, one press and some patience replace a walk to each device, as long as the old Wi-Fi still runs.
- `devices` asks `keys` for passwords also without a device at the cable, once each time that it tells a device to move.
- The rules appear on each manager of a unit. The passwords have to be in the file of the one that moves the devices.
