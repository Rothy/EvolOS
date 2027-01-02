# ADR 0051: Several EvolOS manage the same devices as a unit

- **Status:** Accepted by the maintainer on 2027-01-02. The points marked with a date were decided before.
- **Date:** 2026-12-27
- **Changed on 2026-12-31:** a person can change devices at every managing PC, also at the same time as somebody else. This is [built, with limits](#what-is-built-of-this), and nobody has tried it on two real PCs yet.
- **Changed on 2026-12-29:** several managers work at the same time, and computers can belong to a unit without managing it. This is decided. The first half is built, and [the second one is not](#every-manager-can-change-everything).

## Context

Today, each EvolOS has a [list of devices](0027-device-management.md) of its own. If its PC or its stick breaks, the devices know nobody else any more, and each of them needs the cable again. [Automations](0052-automation.md) make this worse: they depend on something that must not simply be gone.

The maintainer decided on 2026-12-27:

- There can be several managements in one network, and not everybody needs one.
- A person founds a **unit** on purpose, also with the devices that are paired already, and gives it a name. The EvolOS where this happens becomes its **active manager**.
- Units can be found in the network. Another EvolOS can join and becomes a **passive manager**.
- The active one always sends the passive ones all that they need to take its place.
- A passive one can become the active one. Normally the old one steps back first. If it is broken, it also works without it.

Open was how the devices learn about a change. Should they simply trust the active and one passive manager and report to both?

## Decision

### Without a unit, everything stays simple

Whoever has one PC and three devices pairs them and uses them. EvolOS does not ask for a unit. `Start a unit` in the chat, or a button in the list of devices, founds one and takes along the devices that are there. An EvolOS belongs to one unit at most, for now, and so does a device.

### Every manager has its own key

The managers do not share a key. A shared one would be easy, because the devices would not notice a change. But then two could give orders at the same time, and a lost stick could never be excluded again without pairing every device once more.

So a unit is a **list of managers**: the public key and name of each. The active one keeps it and gives it to the managers and the devices.

### Each change of the active manager has a number

This is the answer to the open question. Devices trust the managers in the list, but they **obey only one**: the one with the highest number that they have seen.

1. The unit starts with number 1. Every change makes it higher.
2. A manager that becomes active visits each device and says its number.
3. The device compares. A higher number from somebody in its list: it obeys this manager from now on and keeps the number, also without power. A lower one: it refuses and tells the higher number.
4. A manager that hears a higher number from another manager becomes passive at once. A device alone is not enough for that: otherwise one device that somebody took over could end every manager. It only makes the manager look for the other one.

So a device needs nothing from the old manager, and one that was off during the change learns it with the next visit. If two passive managers take over at the same moment with the same number, the one with the higher key wins everywhere, because each device decides in the same way.

This is an old and proven idea: distributed databases call it a term with fencing, for example [Raft](https://raft.github.io/raft.pdf).

**What this means on a device,** after a look at the firmware:

- The number counts only for managers, which have a mark in the list of owners. A development PC or a phone is an owner without this mark, and the number does not concern it. The cable always works.
- A lower number blocks orders, not reading. So a passive manager can check for itself whether a device is there.
- The device compares the number for each order, not only at the start of a connection. Otherwise an old manager could go on for as long as its connection lives.
- The list of managers has a version, made of the number and a counter. So a late message never brings back a manager that was removed.
- The list and the number are saved together, because a power cut could leave one without the other.
- The number may grow by at most 1000 at a time. Otherwise a stolen key could take the highest one that exists, and nobody would get past it. The way out is always the cable.

**Two powers are kept apart** (decided by the maintainer on 2026-12-27):

- **The active manager may add and remove managers on a device without the cable.** Otherwise a new manager would mean a walk to every device. It needs a right of its own for this, "manage", which a device gets once over the cable. Nobody can give more than they have.
- **Joining a unit does not include installing firmware.** Devices keep a separate list of whose firmware they trust. The view shows that this right is missing.

**Devices do not report to two managers.** They tell their state to whoever visits them, and keep their [last changes](0046-desired-and-reported.md) until then. The passive managers hear everything from the active one. After a change, the new one visits all devices, and this is more reliable than an old copy.

**A device does not need a manager to work.** Its rules, and [what devices do together](0050-devices-talk-directly.md), go on during a change.

**How a device keeps it,** from firmware 0.7 on:

- The list of managers is one record with the owners: each owner has a mark if it is a manager, and beside them are the number, the counter and the manager that leads now. So nothing is kept twice, and nothing can be saved by half.
- **A manager that is removed also stops being an owner, in the same step.** The number does not concern owners without the mark, so otherwise a lost stick could go on giving orders.
- Only the cable makes the first list, together with who leads. Whoever is in it has the right "manage". A device that was paired before needs the cable once, because it cannot know which of its owners is a manager and which a development PC. A new one gets the list while it is paired.
- Over the network, only the manager that leads changes the list. It cannot give a right that it does not have, cannot remove itself, and cannot change the number at the same time.
- A manager says its number once for each change, not with each order. The connection proves the key, and the device compares it with who leads. If that changes during an update, the new one starts the update again.
- Requests that only read are listed by name, because some of them need the right to develop today.
- EvolOS sends these requests only to a firmware that has them.

### Every manager can change everything

The maintainer decided on 2026-12-29 (translated): "Activating the management on a PC for a group needs a hurdle, but then I can open it no matter where and also work in parallel?"

**A person does not have to know which manager is the active one.** Each shows all devices with their state, and each changes them. A request goes to the active one, is done there, and the answer comes back. So one manager still keeps the order, and a device still obeys exactly one. If two people change the same thing, the last one counts, and both see it at once.

**The hurdle is joining as a manager.** The person at the new computer chooses "It is only operated" or "It manages, too", and both people compare six digits. At most four can manage, as many as a device can know as its owners.

**A computer that is only operated** gets the name of the unit and the keys of its managers, and nothing else: no list of devices and no key for them. It can have devices of its own. A unit has room for 250.

**What is built of this:** every manager sees how another computer of the unit is, updates it, restarts it and operates it, see [ADR 0073](0073-operate-another-evolos.md). A person can [change the devices at each of them](#what-is-built-of-this). A computer that is only operated is not built, so whoever joins becomes a manager.

**The maintainer decided on 2026-12-31** that a person can change devices at every managing PC, also at the same time as somebody else. From this follows:

- What a person wants at another manager is done by the active one, as if somebody had asked at its own screen. Only the one who asked gets the answer, and all see what became of it.
- While the active one answers, the others show what it says. Without it, they show their own copy, say so, and offer nothing that cannot work.
- If two people change the same thing, the last one counts. But a change that was made without having seen the newest one is not done, and the person reads that. Otherwise a right that somebody has just taken away would come back.
- **Nothing waits for a connection, and nothing is done later.** A wish leaves at once, or the person hears that nothing was changed. If the connection ends before the answer, they hear that nobody knows. The only exception is a device that was just paired: it belongs to the unit already, so its place in the list is asked for again.
- **No password travels.** So moving devices to another Wi-Fi over the network stays at the active manager, see [ADR 0077](0077-another-wi-fi-for-a-group.md).
- A right that a device gives to a single manager does not count for what this one asks the active one to do. EvolOS gives all managers the same rights, and only the tool for developers can do it differently.

### What two managers say to each other about this

[`services/devices/src/desk.rs`](../../services/devices/src/desk.rs) has every message and the side of the active manager, and [`front.rs`](../../services/devices/src/front.rs) the side of the others. The messages use the connection that the managers have already, beside the list and what Automation says.

- **The active manager begins,** as soon as the other one has the newest list: `Here`, with the number of the form. Before that, the other one says nothing. An EvolOS before 0.8.0 would end the connection at a word that it does not know, and gets none.
- **The form is one number for all bytes** that can be inside. Two managers with different numbers do not try to understand each other, and the page says which computer needs the update. A test keeps the bytes of every message and every value in it. It fails when one of them changes, and then the number goes up.
- **To the active manager** go `Open` for a new chat, `Ask` with exactly what the chat asked, `Heard` for the events that the chat took, and `AtCable` and `Paired` for a device at the cable there.
- **From it** come `Event`, the first word to each wish as `Took`, and `Complete` once everything that is there was named.
- **Events are states and no list of messages.** At most 16 are on their way. For everything else, the active manager remembers only that it is old. So a slow computer holds up nobody and gets the newest state.
- **One table says for each request where it is done, another one for each event who gets it.** Both sides look there. An event that would restart a computer, show a question or install something never leaves its own one, and is dropped if it arrives.

### What is built of this

**On each manager, also while somebody else does it on another one,** a person can:

- see all devices with their state, values, screen, firmware and Wi-Fi
- switch, read, name, tag, sort into folders and remove them, give rights, and add and accept functions
- let two devices work together, and end it
- install new firmware, from the stick of the active manager
- say which Wi-Fi all devices or a group should use, and stop a move
- plug in a new device and add it, or give a known one its Wi-Fi over the cable. The password comes from the file of keys of the PC with the cable
- give the unit another name, and remove another manager, but not the active one

The pages do not say "active" and "passive" any more. They say which computer "keeps the list".

**Without the active manager,** the others go on showing what was there last for ten seconds. Then they show their own copy, say why nothing can be changed, and offer only what works. The connection itself counts as lost after 25 seconds of silence. A known device still gets its Wi-Fi at the cable of each PC.

**What still needs the active manager itself:**

- moving devices to another Wi-Fi over the network, and another Wi-Fi for one device on its page, because both need a password. The others lead to its page, where a person can operate it
- letting another EvolOS join
- choosing where [Automation](0056-automation-beside-devices.md#active-and-passive-once-for-all) runs. Its list switches something only where Automation runs. The page of a device and an order in the chat work everywhere

**Limits:**

- **If the active manager is off, nobody changes anything** until it is back or a person takes over.
- **If the network was cut and two managers were both active, the changes at the one that loses are lost.** This can now also hit a person at a third PC, for up to about 65 seconds after the network is back. That time is calculated, not measured.
- An open page keeps one of the six connections to devices busy. With a page open on each of four managers, two are left for all others, and those are visited about three times less often. This too is calculated, not measured.
- A device that got its Wi-Fi at the cable of a manager without a connection to the active one is not known there as such. A move that runs can take it along again.
- If a device was just paired and the active manager does not answer for two minutes, the device belongs to the unit, but it is in no list. Plugging it in again adds it with one click.
- If a manager is removed, a switch that it wanted before and that waits for its device is still done, for at most eight seconds.
- Tags that somebody typed replace what somebody else saved in the meantime, if the new ones had already reached that screen. The page shows them beside the field.

**Tested with unit tests on a PC:** both sides alone, both together, and [two whole computers with a cable](../../tests/arriving/src/tests/together.rs), with the code of a real device. They cut the connection at every step while a device is paired, let two people add devices at the same time, and play many random orders of messages. In QEMU, `tests/qemu/boot_test.py "changes a device from another computer"` does it with two virtual PCs and one made-up device: both change it, the first PC goes off, and the second one says why nothing can be changed until it is back. It passed on 2026-12-31. Two real PCs have not been tested, and neither has a real device.

### Two ways to change

| | Planned | Emergency |
|---|---|---|
| When | An update, a move, another PC | The active one is broken or gone |
| Who starts it | A person, on either of both | A person, on a passive one |
| 1 | The active one finishes its orders and takes no new ones | EvolOS says since when the active one is missing, and how old its own copy is |
| 2 | It sends the last state. The passive one confirms that it has all of it | The person agrees |
| 3 | It becomes passive | |
| 4 | The other one becomes active with the next number and visits all devices | The passive one becomes active with the next number and visits all devices |
| Can be lost | Nothing | What the old one did after its last contact |

[Automation](0056-automation-beside-devices.md#active-and-passive-once-for-all) remembers what a person wanted from each thing. The maintainer decided on 2026-12-29 that a planned change may lose what was wanted in the last two seconds. That is only a note, never a switch and never a device.

If the planned way stops in the middle, the old one takes over again. Its number is higher by two, because the other one may have become active without being able to say so. If the broken one comes back, it hears the higher number and becomes passive. It shows what only it knew, and a person decides about that.

**With two managers, a person decides about an emergency, never a program.** If the connection between both is cut, each sees the other one as missing, and no trick can tell who is right. From three managers on, more than half of them can decide by themselves. That can follow later.

**In a network that is cut in two,** each device still obeys only one manager. But different devices can obey different ones, until the parts are together again. EvolOS says this before an emergency change.

### What the passive managers get

| Sent | Not sent |
|---|---|
| Devices with names, tags, functions and rights, folders, the list of managers, centers, automations, the names in the [rules for Wi-Fi](0077-another-wi-fi-for-a-group.md) | The private key of the manager |
| Who runs [Automation](0056-automation-beside-devices.md#active-and-passive-once-for-all), and what it remembers | |
| | Keys from `keys.kdbx`: [EvolOS copies them only from a stick](0025-models-in-the-cloud-and-keys.md). How they get to another manager is [issue 5](https://github.com/Rothy/EvolOS/issues/5) |

The state has a version made of the number of the active manager and a counter. A manager takes only a newer one, as a whole, and saves it. There is no merging, so there are no conflicts.

**A passive manager shows whether it is ready:** how old its copy is, how many devices know it already, and what is missing, such as a key. "Ready: 41 of 43 devices know this PC." Nobody should find that out in an emergency.

It shows all devices, and what a person changes there [goes to the active one](#what-two-managers-say-to-each-other-about-this).

### Finding and joining

**A unit is found with mDNS and DNS-SD** ([RFC 6762](https://www.rfc-editor.org/rfc/rfc6762), [RFC 6763](https://www.rfc-editor.org/rfc/rfc6763)), over IPv6 and IPv4. It is the standard for this. The active manager tells the name of the unit and its number, and nothing about devices. Whoever does not want this turns it off and enters an address.

**Being found gives no access.** To join:

1. On the active manager, a person allows one EvolOS to join. This counts for one try. Otherwise, somebody in between could break off and try again until the digits happen to be the same.
2. The person selects the unit on the new EvolOS. Both connect with [Noise](0030-pairing.md), and each learns the key of the other one.
3. Both screens show the same six digits. They depend on this connection, and each side has fixed its part before it sees the other one, as with [Numeric Comparison in Bluetooth](https://www.bluetooth.com/blog/bluetooth-pairing-part-4/). So somebody in between has one try in a million.
4. The person compares them and agrees on **both** sides. A model can neither start nor confirm this.
5. The active one adds the new one to the list, tells the devices, and sends the state.

This is also how two computers with EvolOS get to know each other in general, see [issue 9](https://github.com/Rothy/EvolOS/issues/9).

**Leaving:** the active manager removes a passive one from the list and tells every device. EvolOS shows which devices have not heard it yet, because those would still trust the removed one.

## Steps

| | What | Who has to change |
|---|---|---|
| 1 | Found a unit, give it a name, see it and end it. The list on the stick keeps the unit with its number | EvolOS |
| 2 | The network accepts a connection, finds units and announces the own one | EvolOS |
| 3 | Join with six digits, receive the state, show whether the passive one is ready | EvolOS |
| 4 | A device keeps the list of managers and the number, and obeys the highest | EvolOS, [EvolOS Embedded](0029-evolos-embedded.md) and `sdk/device` |
| 5 | Change the active manager, planned and in an emergency | EvolOS |
| 6 | All managers work at the same time | EvolOS |

**Steps 1 to 5 are built,** but there is no way to enter an address. In a network that does not pass on multicast, a unit is not found. **Of step 6,** changing devices at every manager is [built with limits](#what-is-built-of-this). Still missing are computers that are only operated, joining at every manager, and going on without the active one.

How it works in the code:

- [`services/network`](../../services/network/src/units.rs) opens TCP port 48631 only in a unit, on every member, and UDP port 5353 only while it announces one or looks for one. A connection from an address outside the home is ended before anybody reads from it. At most six can come from others. A search believes only the address from which an answer really came, not the one inside it. Whoever is not in the list of managers gets no answer.
- [`sdk/unit`](../../sdk/unit/src/lib.rs) does everything else. It knows nothing about devices: a part, such as [device management](../../services/devices/src/devices.rs), only says what its state is. Who belongs to the unit and who is active are two values in it. The passive manager calls the active one, says every ten seconds which version it has, and gets the whole list if that is not the newest. A connection whose first byte is 3 is a [direct call](0073-operate-another-evolos.md) from one manager to any computer of the unit. It carries one question and never the list.
- A second kind of part follows device management: a `Follower`, such as [Automation](0056-automation-beside-devices.md#active-and-passive-once-for-all). The active manager says on which member it runs, keeps its state and gives a copy to all. If the devices change hands, it comes along unless a person separated it. The maintainer decided this on 2026-12-29. The copy leaves only after the list, and the next one only after the last one was confirmed. For a planned change, the next active manager has to confirm the newest one first. Before it says that it is active, it waits up to five seconds until its stick has it.
- For these messages, the first word of a passive manager that knows such parts is a `Have` with the version number 0, which no unit has. An older EvolOS takes it as "has something else". Only whoever said it gets the new messages. A message that an EvolOS cannot read is skipped and does not end the line, so later ones need no such sign.
- The version has a third part besides the number and the counter: a stamp by chance. After a power cut, the active manager can have lost its last changes and counts the same numbers again. The stamp tells the two apart, and what the active one has counts.
- When the active manager connects to a device, it asks for the list before anything else, says its number if somebody else leads there, and brings the list up to date. So every device learns a new or a removed manager with the next visit. While it is paired over USB, a device gets the list at once, also without a unit. A device of a unit that this EvolOS does not know stays in it.
- If a device knows this EvolOS as its leader, but with a higher number, the unit goes on with that number.
- A device with an older firmware is only asked for its owners. It can be used as before, but it obeys every owner.
- For a planned change, the active one says which version it has. Only a passive one with exactly this version and a stick that works becomes active, and says so. Until then, the old one gives no new orders, but is still the active one after a restart.
- Every active manager looks for its own unit when it starts, and once a minute. If it finds a higher number, it calls and takes the list from there, as a passive one does. The number that it finds proves nothing, only the key of a manager in its list does.
- An active manager that becomes passive in this way names the devices that only it had.
- In the emergency, EvolOS refuses to take over as long as the active one is connected.
- Only an EvolOS without devices and without a unit can join. Otherwise its own devices would be lost, because nothing is merged, and the active manager could not talk to them.
- A unit has at most four managers, as many as a device can know as its owners.
- An older EvolOS refuses a list with a unit and leaves it as it is, because it would lose the unit when saving.

`tests/qemu/boot_test.py "joins the unit"` starts two computers in one network and changes the active one in both ways. The tests of `services/devices` lose each message of a change once, restart three managers at any moment, and check with the code of a real device that it never obeys two of them. Two real PCs with a real device have not been tested.

## Alternatives

- **Devices trust and report to two managers.** It works until both give different orders. The number prevents that, and trusting them alone does not.
- **All managers share the key of the unit.** See above.
- **All managers write their own list, and the lists are merged.** A device obeys one manager, so one is needed beside the merging, and it is hard to explain.
- **A shared address that moves to the active one,** as with VRRP. Devices would find it easily, but an address proves nothing, and EvolOS calls the devices, not the other way round.
- **A server in the cloud decides.** Then the home depends on the internet.
- **A certificate for each manager, signed by the unit.** A device that was off for a long time could then accept a manager that it never heard of. But somebody would have to keep the signing key, and its loss would be the same problem again. It can be added later.

## Consequences

- A device knows at most four owners today, and has room for eight. An older EvolOS cannot read a longer list.
- **Going back to an older firmware is safe.** The list lies behind the owners in the same record, where an older firmware sees nothing. If that one changes the owners, the device forgets the unit, and needs the cable once.
- A device that was off when a manager joined does not know it. If the old active one breaks before it could tell the device, this device needs the cable. The display of what is ready shows it.
- EvolOS accepts connections for the first time. The cell `network` allows it only on one port, only at home, and only for a cell that asks for it. Without a unit, no port is open. In a unit, every member listens on it, not only the active one.
- A stick that is lost can take over the unit until it is removed from the list. That is no worse than today, where the stick holds the only key. It can also restart and update the computers that [allow it always](0073-operate-another-evolos.md#consequences).
- EvolOS has to run for months to be a good manager. It cannot yet.

## Open

- If the new active manager loses its power in the second between its answer and the end of saving, both are passive. A person then lets one of them take over. The same can happen if an active manager loses its power and forgets that it became active, while another one already has its new list: that one then looks for it until a person takes over there.
- A manager that was removed while it was away still believes to be active when it comes back. The others ignore it, but it does not say so.

- Devices that were paired without the right to develop cannot be introduced to a manager or get rules. They need the cable once more.
- Whether a device can belong to two units, for example a heater of the house and of a flat
- How a unit in the cloud or over several places works, see [the roadmap](https://github.com/Rothy/EvolOS/issues/57)
- How fast the new manager reaches hundreds of devices. This has to be measured.
