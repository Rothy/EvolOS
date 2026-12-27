# ADR 0029: EvolOS Embedded for microcontrollers

- **Status:** Accepted
- **Date:** 2026-12-25

## Context

EvolOS should reach as much hardware as possible. A microcontroller such as the ESP32 is too small for it: it has no room for a language model and cannot separate cells. But it can switch, measure and keep working while every PC is off.

[ESPHome](https://esphome.io/) is widely used for this. It turns a description into a firmware for exactly one device. What is connected and what the device does are fixed in that firmware, so a new rule means building and installing it again.

What exists of this decision is in [`embedded/`](../../embedded/README.md).

## Decision

**Two products.** EvolOS runs on computers, EvolOS Embedded on microcontrollers. A further level between them can come when somebody needs it.

**A firmware of our own, in Rust.** There is one for each type of chip. What is connected to which pin, and what the device does by itself, is data that can change while it runs. So most wishes need no new firmware.

**Three levels, each useful without the next:**

| Level | Example | New firmware |
|---|---|---|
| Control | Switch on the LED | No |
| Rules, run by the device itself | Switch it on for 30 seconds when the button is pressed | No |
| Development | Support a new sensor | Yes, until abilities can be added while the device runs |

**EvolOS manages the devices.** It knows which ones are paired, what they can do and what is connected to them. Being in the same network never gives access.

**The AI can do everything a button can,** through the same [list of actions](0013-one-list-of-actions.md): list, describe, switch, make rules, update. It sees named functions such as "garden light" and never bare pins. Fixed rules check each wish, and a person always agrees before firmware is written.

**Three rights for each device:** observe, control and develop. None includes the next one, and only a person gives them. Things that can do harm, such as motors and heaters, need their own consent.

**Three ways to install:** from a website in the browser for the first time, over the network for updates, and by USB from EvolOS. Updates are signed, and a device that does not start with the new version returns to the old one.

**Anybody can run the website themselves.** We run the main one. It consists only of files, brings everything it needs and works from any web server, also inside a company without the internet. Where EvolOS looks for updates can be changed in the same way.

**A small protocol of our own between EvolOS and the device.** MCP stays on the side of EvolOS, so the firmware stays small.

**Extras are abilities.** Whoever wants one adds it to a device. Compatibility with ESPHome is one of them, so that other systems can use the device.

## Alternatives

- **Only ESPHome.** It knows far more sensors than we will for a long time. But rules and hardware are part of the firmware, which is the opposite of what we want.
- **Extending ESPHome.** Its code for the device is under [GPLv3](https://github.com/esphome/esphome/blob/dev/LICENSE), and we would depend on its structure. Speaking its protocol needs neither.
- **An MCP server on every device.** It would cost space and gain nothing, because EvolOS checks the wishes anyway.

## Consequences

- We start with few sensors. Existing drivers in Rust help.
- The first chip is the ESP32-C3, because the normal Rust compiler builds for it and boards are cheap and at hand. The ESP32-C6 fits for the same reason and can follow. The ESP32 came second, although it needs the compiler of its manufacturer, because many boards with a screen use it.
- A device tries another network before it keeps it, and otherwise goes back. So its network can be changed from far away.
- Wi-Fi needs closed parts of the manufacturer. Before we pass them on, their license has to be checked.
- Returning to the old version depends on the bootloader, so it has to be right from the first installation. The one that `espflash` installs cannot do it, [ours](0028-updates-for-devices.md) can. Boards that still have the other one need the cable once more. The memory already has two places for the firmware.
- A copy of the website can offer our signed firmware or its own. Updates for its own need its own key, and a person has to trust that key first.
- Browsers allow access to USB devices only on pages with HTTPS or on the same PC. A website inside a network therefore needs a certificate.
- Pairing is also needed for sharing keys, for a strong computer that serves the home and for remote management. It is built once.
- Home automation is a topic of its own, see [ADR 0048](0048-home-automation.md). Controlling devices that run ESPHome is an ability of EvolOS and comes after that.
