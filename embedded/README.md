# EvolOS Embedded

A small firmware of our own for microcontrollers. What is connected to a device is data, so the same firmware switches a lamp here and reads a door there. Why it is built this way: [ADR 0029](../docs/adr/0029-evolos-embedded.md).

**Today:** It finds [sensors and screens](#parts-on-a-bus) by itself. It runs on the ESP32-C3 and the ESP32. Over a USB cable, a development PC describes what is connected, switches outputs, reads inputs and asks for chip, version, free memory and the reason of the last start. The device also joins a Wi-Fi network. Once it is paired with the PC, all of this works over the network too, encrypted. It runs [rules](#rules) by itself and [uses other devices](#devices-that-use-each-other) directly. It takes [signed updates](#updates) and goes back to the old firmware if a new one fails. EvolOS [pairs a device over USB and reaches it over the network](../docs/testing.md#manage-a-device).

| Folder | Content |
|---|---|
| [`core/`](core) | What a device does on every chip, without any hardware. Tested on your PC |
| [`parts/`](parts) | Drivers for sensors and screens, for every chip and board |
| [`espressif/`](espressif) | The firmware for chips of this manufacturer. What differs between them is one file per chip in [`src/chip/`](espressif/src/chip) |
| [`ti/`](ti) | The first steps on a processor of Texas Instruments, for [old devices](../upcycling/README.md). Not tried on a real device yet |
| [`recognize/`](recognize) | Says [what is connected](#what-is-connected) to a USB port |
| [`cable/`](cable) | The tool for the development PC |
| [`../sdk/device/`](../sdk/device) | The messages between both |
| [`../sdk/secure/`](../sdk/secure) | The encrypted connection, for both sides |

## Try it

You need a board with an ESP32-C3 or an ESP32, and a USB cable that carries data. The tool downloads [`espflash`](https://github.com/esp-rs/espflash/releases), unless it is on the `PATH` or its path is in the environment variable `ESPFLASH`. **Installing replaces what is on the board.**

```text
python tools/embedded.py esp32c3
cargo run --target x86_64-pc-windows-gnu -p evolos-cable -- about
```

`--target` is the one of your PC, `rustc -vV` shows it as `host`. With several boards, both need `--port`, for example `--port COM5`. The other commands of the tool:

```text
describe embedded/cable/boards/super-mini.toml
functions
switch light on
read button
watch button
wifi join "name of the network"
wifi
wifi leave
```

[`boards/`](cable/boards) has descriptions for the ESP32-C3 Super Mini and the ESP32-Azure IoT Kit that need nothing connected.

**The ESP32 needs the Rust compiler of its manufacturer.** [`espup`](https://github.com/esp-rs/espup) installs it: `espup install --targets esp32`. On Windows, it also needs the linker of Microsoft. Without that, build on Linux and give the result to `tools/embedded.py esp32 --built FILE`. Name the port, because the USB chip on these boards is also in many other devices.

If the build on Windows asks for `dlltool.exe`, `Cargo.lock` lost a choice: the package `winapi-util` has to use `windows-sys` 0.52.0. Newer ones need a program that the GNU toolchain of Rust does not bring completely.

## What is connected

```text
cargo run --target x86_64-pc-windows-gnu -p evolos-cable -- look
```

This looks at everything on the USB ports, also at boards that you know nothing about:

```text
COM7: ESP32
Id: 30:ae:a4:00:00:00
Memory: 4 MB
Firmware: "blink", version "1", built Mar 4 2024 with v5.1.2
EvolOS Embedded runs on this chip
```

- **It only reads.** The firmware stays as it is, but a device without EvolOS Embedded starts again.
- Many boards have a USB chip that says nothing about what is behind it. Such a port is only listed, because a machine could be there that must not restart. Name it to look behind it: `--port COM7 look`.
- It knows eleven chips of Espressif. EvolOS Embedded runs on the ESP32 and the ESP32-C3.
- It cannot see what is soldered to the board. [Parts on a bus](#parts-on-a-bus) are found once EvolOS Embedded runs.
- If nothing answers, hold the button BOOT while you connect the cable, and look again.

## Save and replace what is on a board

```text
cable --port COM7 save old.bin
cable --port COM7 replace new.bin old.bin
```

`save` writes the whole memory of the chip to a file, whatever is in it. `replace` does the same first, and only then puts the other file there. So the way back is the same command with the saved file.

- **It takes a minute** for 4 MB. The chip adds up each piece itself, so a damaged one is found and sent again. Empty pieces are not sent.
- `python tools/embedded.py esp32 --save-all new.bin` makes the file with EvolOS Embedded for a new board. The tool still needs `espflash` for it.
- **A saved memory can contain passwords**, for example for the Wi-Fi. Keep it to yourself.
- It works with the chips on which EvolOS Embedded runs. A chip that is locked or encrypted is left alone.
- If the cable is pulled out while it replaces, the board does not work, but it still takes the next `replace`. Put the first saved file back then, because the new one is only half of something.

## Parts on a bus

Many sensors and small screens share two wires, called I2C. The description names only these two pins:

```toml
[[bus]]
name = "parts"
data = 25
clock = 26
```

The device finds the parts itself, also one that you connect later. `parts` shows them:

```text
HTS221 (address 0x5F): temperature 26.6 °C, humidity 48.6 %
BH1750 (address 0x23, probably): light 85.0 lx
FBM320 (address 0x6D): pressure 957.8 hPa, temperature 26.2 °C
SSD1306 (address 0x3C, probably): works
```

- **A screen shows the name of the device and the first two values** as soon as it is connected.
- "probably" means that the part has no number of its own, so only its address fits.
- `health` shows since when each part works or is gone, how old its last value is and how often it went away. The device counts from its start and forgets this when it starts again.
- `screen` shows on your PC what is on the screen of the device.
- [`parts/`](parts) lists all drivers and says how to add one.
- If the device does not find a part, check its power and whether the two wires are the right way round.

Why it works this way: [ADR 0031](../docs/adr/0031-parts-on-a-bus.md).

## The helper for old devices

A board with an ESP32-C3 helps to find out what the contacts of an unknown board do. It measures voltages and listens to serial ports, and it never sends. It needs EvolOS Embedded 0.9.0 and no description. Why: [ADR 0071](../docs/adr/0071-one-helper-for-old-devices.md).

**EvolOS makes it for you.** Write `upcycle` and the name of your old device. If the AI wants to measure something and you have no helper, plug in an ESP32-C3 with 4 MB and select **Make it my helper**. This replaces what is on the board. Then the page shows each value while you touch a contact, and the AI goes on with it. The commands below do the same from a development PC.

**Never use it on a device with mains voltage inside, and never on more than 13 V.** The helper is connected to your PC, so a mistake can reach the PC too.

```text
unknown board                                 helper (ESP32-C3)

ground   ------------------------------------ G

contact  ----[ 100 kOhm ]----+--------------- pin 3   measuring, up to 13 V
                             |
                        [ 22 kOhm ]
                             |
                             G

contact  ----[ 1 kOhm ]---------------------- pin 4   listening, up to 3.3 V
```

A capacitor with 100 nF between pin 3 and G makes the values calmer, but hides short changes.

1. Unplug the unknown board. Connect its ground with G of the helper. The metal around a socket is often the ground.
2. Plug the unknown board in. Run `voltage` and touch one contact after the other with the wire for measuring. Do not connect two contacts with each other.
3. A contact with about 3.3 V may be a serial port at rest. If it changes while the board starts, it is a good candidate.
4. **Only if it never has more than 3.3 V,** connect it to the wire for listening. Run `listen` and start the unknown board again.

```text
cargo run --target x86_64-pc-windows-gnu -p evolos-cable -- voltage
cargo run --target x86_64-pc-windows-gnu -p evolos-cable -- listen
```

- `listen` finds the speed by itself. What arrives before that is lost, so start the board once more to see the beginning.
- What a board says can contain passwords and network names. Read it before you share it.
- Without the resistor to G, `voltage` shows random values, because the pin touches nothing.
- `voltage` cannot tell the ground from a contact that leads nowhere. Both show 0.0 V.
- The ESP32 can listen, but not measure yet.

**Tried on 2026-12-29** on an ESP32-C3 Super Mini without any wires: it takes the update over the cable, measures, listens, and refuses pins that are in use. Nobody has compared a voltage with a meter or listened to another device yet. EvolOS has made a helper only in QEMU, from a board that is a program. The same content, written with the tool on a PC, starts and measures on a real ESP32-C3.

## Rules

A device does its work alone, also while your PC and EvolOS are off:

```text
rule light repeat 1 1
rule light pressed button 30
rule fan measured 0x5F temperature 26 24 longest 3600
rules
state fan
```

The first one lets a light blink. The second one switches it on for 30 seconds when somebody presses the button. The third one cools: on at 26 °C, off at 24 °C, and never for more than an hour at a time. If the first number is the lower one, it is the other way round, for example for a heater. All times are in seconds.

- **A new rule needs no new firmware.** The device keeps it and goes on with it after a restart.
- **An output has one rule.** A new one replaces it, so two rules never work against each other. A device keeps up to eight.
- **If the value is missing, the output goes to its safe state,** for example because somebody pulled out the sensor.
- **`longest` holds for everybody,** also for a person who switches the output, and also while the rule is stopped. It ends when the output is switched back.
- **Each press begins the time anew.** `longest` limits how long that can go on. An input that stays on counts once. Firmware before 0.10.1 lets the first time run out.
- **A person comes before the rule.** After `switch`, the rule waits until `resume`, or until the device starts again. A light that you turned off then stays off until the next press.
- `state` says what is desired, by whom, what the pin really does, and why both differ.
- `rule light stop` keeps a rule without running it, `start` runs it again, `remove` deletes it.
- A rule goes when its output or input gets another description. So it never switches something new that has an old name.

Times are not exact enough for pulses below a tenth of a second. A rule is no protection for people or against fire: use a fuse, a thermal switch or whatever the device needs. Why it works this way: [ADR 0046](../docs/adr/0046-desired-and-reported.md).

## Devices that use each other

A button on one device can switch a lamp on another one, without EvolOS and without your PC in between. Pair both devices first, and connect them to the same network. Then:

```text
--device Button connect lamp Kitchen light
--device Button rule lamp pressed button 30
```

The first line introduces them: the device "Button" may switch the output `light` of "Kitchen", and calls it `lamp`. The second one is a normal [rule](#rules).

EvolOS can introduce them too: open the page of the device that should switch, and choose *Use something of another device*. *End* on the same page ends it on both. The rule still needs this tool.

- `state lamp` says what the button wants and what the lamp really does, or that it does not answer.
- `events` shows the last twelve changes of a device, also those from while you were away.
- **The other device may use this one function and nothing else.** `permits` lists who may, and `forbid` ends it. `targets` and `disconnect` are for the other side.
- The last wish counts, whether it comes from a person or a device.
- If the button fails, the lamp keeps its state. Give its output a `longest` time if that matters.

Why it works this way: [ADR 0050](../docs/adr/0050-devices-talk-directly.md).

## Wi-Fi

The network belongs to the device and never to the firmware, so it can be changed at any time without installing anything. The [messages](../sdk/device/src/network.rs) are the same for everybody who may change it: the cable, a paired PC over the network, and EvolOS while pairing. A screen on the device can follow.

- **A new network is only tried at first.** The device keeps it when it could connect. An address of IPv4 is not needed, but the device waits 15 seconds for one. After three failures, it goes back to the one it knew and says why. A wrong password therefore locks nobody out.
- The tool asks for the password. It is not shown, and no answer of the device contains it.
- **On the device, the password is not encrypted.** Whoever holds the board can read it. For trying things out, a guest network is a good choice. `wifi leave` overwrites it.
- The device has two addresses: one with IPv4 from the router, and one with IPv6 that never changes, but is valid only inside the own network. It has no IPv6 address for the internet.
- **Some small boards cannot sign in with full transmit power.** If the sign-in expires (reason 2), the device tries again with less, down to 8.5 dBm. What works stays until the next start.
- Only 2.4 GHz, and networks with WPA2 or without a password. No networks that allow only WPA3.
- Never write the name or password of a real network into a file of this repository.

### A new password, or another network from far away

From firmware 0.10.0 on, a device keeps two networks. Why: [ADR 0081](../docs/adr/0081-two-networks-on-a-device.md).

**Before you change the password in the router,** tell each device the new one. It stays in the network and goes on with the new password as soon as the old one fails:

```text
--device Kitchen wifi prepare Home
```

After the change, forget the old password: `--device Kitchen wifi confirm second`. If you mistyped the new one, set the old one in the router again, and the devices are back.

**To move a device to another network,** use `wifi move` instead of `wifi join`. It comes back unless you confirm within two minutes that you reach it there. That also helps if it ends up in a network where you do not:

```text
--device Kitchen wifi move Garage
--device Kitchen wifi confirm trial
```

- `wifi networks` shows both networks, which one the device uses and what failed last.
- With `keep` at the end, `confirm` keeps the other network as the second. The device uses it when the first does not work, and looks once an hour whether the first is back.
- **Whoever holds the board can read both passwords.** `wifi leave` overwrites both.

## Pairing

A device answers over the network only to its owners. The cable makes you one:

```text
pair Kitchen
--device Kitchen switch light on
```

- `pair` names the device and exchanges the public keys. The PC keeps its private key and the address of the device in the folder `evolos-cable` of your user settings. If the router gives the device another address, the PC finds it by its [fixed one](#wi-fi). If it does not, for example from Linux, pair again.
- `owners` shows the key of the device and who may use it. `owners add` gives somebody else access, with only the rights you choose: `observe`, `control` or `develop`.
- `managers` shows which EvolOS manage the device together, see [ADR 0051](../docs/adr/0051-units.md). Only the leader gives orders, the others may read. `managers set NAME ...` makes owners to managers, the first one leads. `managers end` ends it. Both need the cable, and with them it is always the way out. Whoever is left out of a new list loses all access.
- `forget` makes the device forget everything, also its own key. Do this before you give it away.
- **Whoever holds the device and a cable can take it over** and read what it has stored.

How it works and what its limits are: [ADR 0030](../docs/adr/0030-pairing.md).

## Updates

A paired device takes new firmware from your PC, over the network or the cable:

```text
python tools/embedded.py esp32c3 --save firmware.bin
cargo run --target x86_64-pc-windows-gnu -p evolos-cable -- --device Kitchen update firmware.bin
```

- **A new firmware is on trial.** If it crashes, hangs, loses power or nobody reaches it within five minutes, the old one starts again by itself.
- **A device takes only firmware from publishers it trusts.** Pairing adds your PC. `publishers add` and `publishers remove` change the list, only over the cable.
- A board that was installed before 2026-12-26 needs `tools/embedded.py` over the cable once more, because it still has another [bootloader](espressif/bootloader). It keeps its settings.

EvolOS can install it too, on request or by itself. Sign the firmware for it, start EvolOS with this stick and open the page of the device:

```text
cargo run --target x86_64-pc-windows-gnu -p evolos-cable -- pack firmware.bin F:\EVOLOS
```

EvolOS signs it once more for the devices that it paired itself. Others have to trust this PC.

How it works: [ADR 0028](../docs/adr/0028-updates-for-devices.md) and [ADR 0055](../docs/adr/0055-firmware-from-evolos.md).

## What you can rely on

- After every start, also after a crash, each output goes to the state its description calls `safe`. Between the reset and that moment, a pin is open. If this matters, for example for a motor, add a resistor that holds it.
- A firmware that no longer reacts is started again after five seconds.
- Pins that the chip needs itself are refused. Pins with a second task are allowed, with a note.
- A description is used only as a whole. If one part is wrong or saving fails, nothing changes. A power cut while saving leaves the old one.
- The state in an answer is measured at the pin.

## Tested boards

| Board | Chip | Tested | Result |
|---|---|---|---|
| ESP32-C3 Super Mini, two of them | ESP32-C3, revision 0.4, 4 MB | 2026-12-26, over USB | Installing, describing, switching and reading back, restart, a crash and a hang on purpose. Both do different things with the same firmware. A person saw the LED and pressed the button. Joining a home network with WPA2, answering a ping, coming back after a restart, and going back after a wrong password. The first ping after connecting was lost each time. On one of them, pairing, switching over the network, also with only the IPv6 address, refusing what an owner may not do, and restarting while paired. Recorded and changed messages had no effect, and many wrong connections at once did not stop it, but [kept its owner out](../docs/adr/0030-pairing.md#consequences) meanwhile. [Good and broken updates](../docs/adr/0028-updates-for-devices.md#measured), over the cable and over Wi-Fi. On 2026-12-27, a [rule](#rules) that lets the light blink, also after a restart, changing it over the cable, the longest time, and the person before the rule, all read at the pin. Over two seconds, the times differed by up to a tenth of a second, including the way over the cable. One of them [switched the light of the other](#devices-that-use-each-other) directly over Wi-Fi, with a rule. It joined a network where it could not sign in before (reason 2), with a firmware that also tries less transmit power. Whether that was the cause was not measured. A person pressed the button of one, and the light of the other went on. Two [managers](#pairing) of which only the leader was obeyed, changing the leader over Wi-Fi, and an older firmware that still found its owners. An update over the cable broke off a few times with older firmware. With 0.7.1, ten in a row worked. On 2026-12-31 and 2027-01-01 with 0.10.0: [two networks](#a-new-password-or-another-network-from-far-away), updates over Wi-Fi to 0.9.1 and back, also one that lost its trial because of a reset, and installing on an erased chip. Not tried: a rule with a sensor on a real board, a network without a password, and days of running with Wi-Fi |
| ESP32-Azure IoT Kit | ESP32, revision 1.0, 4 MB | 2026-12-26, over USB | Installing, describing, switching both lights and reading back, pairing, a good update and one that crashes. Finding and using all six parts on its bus, coming back after a restart, and wrong or held wires, which do not stop it. At rest, the acceleration was 1.0 g. Two sensors agreed on the temperature within half a degree. They sit next to the chip, so they can say more than the temperature of the room. Light, pressure, rotation and magnetism were not compared with another device. A person saw the values on the screen. Joining a home network, pairing, and reading and switching over the network. On 2026-12-27, an update over Wi-Fi, going back after a firmware that crashed at the start, and an ESP32-C3 that switched one of its lights directly. With older firmware, an update over the cable broke off each time, so bring 0.7.1 to it over Wi-Fi. Since then, updates over the cable work and take under two minutes. Once, with the old firmware, nothing from the board arrived at the PC any more until it was unplugged. On 2026-12-28 with 0.8.0, `health` for all six parts, over the cable and over Wi-Fi. On 2026-12-31 and 2027-01-01 with 0.10.0, preparing a second network, coming back from one that does not exist, and the same updates to 0.9.1 and back. Not tried yet: a person pressing the button, and a part that goes away or comes back while it runs |

The checks need no board. They cannot show whether a real one works, so please report yours.
