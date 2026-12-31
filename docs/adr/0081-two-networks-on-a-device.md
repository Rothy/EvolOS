# ADR 0081: A device keeps two Wi-Fi networks and goes back by itself

- **Status:** Proposed. What the maintainer decided on 2026-12-30 and 2026-12-31 is marked, everything else is a proposal
- **Date:** 2026-12-31

## Context

A device with EvolOS Embedded knew one Wi-Fi. That hurt in two cases:

- **The router gets a new password.** Nobody could tell the devices before. Afterwards none of them was in the network any more, and each one needed the cable.
- **A device gets into a network where EvolOS does not reach it,** for example one for guests. It had an address, so it kept that network. Again, only the cable helped.

**Decided by the maintainer on 2026-12-30,** with "ja" ("yes"), and once more on 2026-12-31, with "Ja" to this question: "Soll ich Firmware 0.10.0 bauen, mit der sich Geräte zwei WLANs merken und ohne Bestätigung von EvolOS ins alte zurückkehren?" Translated: shall I build firmware 0.10.0, with which devices remember two Wi-Fi networks and go back to the old one without a confirmation by EvolOS? The question said that whoever holds such a device can then read both passwords.

## Decision

Except for what is marked above, all of this is proposed.

### Four messages

They are in [`network.rs`](../../sdk/device/src/network.rs) and at the end of [`Request`](../../sdk/device/src/lib.rs):

| Request | What it does | Right |
|---|---|---|
| `Networks` | Says which two networks the device keeps, which one it uses, when a trial ends and what failed last | Observe |
| `Prepare` | Keeps a second network and stays in the first. It can have the same name and a new password | Develop |
| `Move` | Goes to another network on trial | Develop |
| `Confirm` | The device was reached here, so this network becomes the first. The other one is forgotten, or stays as the second | Develop, and never over the cable |

`Join` tries a network as before and keeps it as soon as the device has got in. It becomes the only one. `Leave` forgets both. These two always work, so a person with a cable always has a way out.

### How a device decides

- **It tries the first network three times, then the second three times, and so on without end.** So after a new password it finds the way by itself, and also back if the old password is set in the router again.
- **A trial is not saved.** The device goes back if it does not get in after three tries, if nobody confirms it within 120 seconds of the first connection, or if the power fails. A connection that comes and goes does not make the 120 seconds longer.
- **In the second network, it stays without a confirmation.** Devices have to work while EvolOS is off. Once an hour it listens for the first one, without leaving, and goes there if it hears it. If both have the same name it does not, because then it is the same router, and the old password can only fail.
- **Whoever confirms has to say which network they mean.** The device refuses if it is not in this one. Otherwise a late answer could keep the old password and forget the new one, and with one name for both, nobody would notice.
- **Nothing new begins before the last thing is settled.** `Prepare` and `Move` are refused during a trial and in the second network.
- **What failed last** stays readable after the way back, also which of the networks it was. Names are not enough for that.

### Old and new together

- Firmware before 0.10.0 refuses the new requests as not understood. EvolOS never sees a new answer without asking a new question, so an older EvolOS works with new firmware.
- During a trial, the answer to `Network` says that the device is still trying. If nobody confirms, it says that it failed for another reason, because an older EvolOS knows no better one.
- The second network is saved behind the first, where older firmware does not see it. After going back to older firmware, the device is still in the first network.

## Limits

- **Whoever holds the device can read both passwords.** They are not encrypted on it, as before. After a confirmation that forgets the other one, both places in memory are written again, so the old password is gone.
- **Nobody can test a prepared password before the router has it.** If it was mistyped, all devices are away. The old password in the router brings them back.
- **After `Move`, a device can be away for about 7 minutes.** Computed from the limits of each step, not measured. It is only back if the old network is still there.
- **EvolOS does not use this yet.** [ADR 0077](0077-another-wi-fi-for-a-group.md) describes how it moves devices with firmware 0.9.1. Until it knows the new messages, only the [tool on the PC](../../embedded/README.md#wi-fi) uses them.

## Tested

On a PC, with a board in memory: each row of the rules above, a power cut at each byte while saving, and that older firmware still finds the first network.

On a real ESP32-C3 on 2026-12-31. The other network was played by a second board. The tool on the PC did what EvolOS will do:

| What | Result |
|---|---|
| The router gets the password that the device was prepared for | In it again after 34 to 42 seconds, 3 of 3 |
| The router gets the old password again, before anybody confirmed | In it again after 34 and 35 seconds, 2 of 2 |
| A move that nobody confirms | It leaves after 120 seconds |
| A move with a wrong password | It gives up after about 15 seconds |
| The new network goes away during the trial | It gives up after a few seconds |
| Confirming the second network, and a trial, over the network | The device stays connected |
| The first network is there again | It is heard and used after 32 seconds, with a look every 40 seconds instead of each hour |
| Listening for the first network while it is away | 126 questions over the network, all answered, the slowest after 2.2 seconds |

On an ESP32 board: preparing a network and taking it back, and a move to a network that does not exist. It was back after 16 seconds.

On both boards on the same day, with updates over Wi-Fi from the PC: from 0.10.0 to 0.9.1, to a 0.10.0 that lost its trial because of a reset, and to 0.10.0 again. After each step, the connected parts, rules, owners, publishers and permits were the same, the paired PC reached the device over the network, and its rule went on. The second network was still there after the time with 0.9.1.

Not tested: a real router that changes its password, an access point that stays silent, and a look after a whole hour.

## Alternatives

- **Keep a new network as soon as the device has an address.** That is what `Join` does. An address does not mean that EvolOS reaches the device.
- **Go back from the second network too if nobody confirms it.** Then a device would leave a network that works, only because EvolOS is off.
- **Keep more than two.** It would mean more passwords on each device, and nobody has needed it yet.
- **Send the password only encrypted for the device.** Still open, see [ADR 0076](0076-wi-fi-for-devices.md#the-cell-devices-sees-the-password-for-a-moment).

## Consequences

- A new password for the Wi-Fi needs no cable, if the devices got it before the router.
- Firmware 0.10.0 has to be on a device before the password changes.
