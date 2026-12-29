# ADR 0072: Hardware is in Setup, Devices are those with a name

- **Status:** Proposed. The maintainer asked for it on 2026-12-29 and has not reviewed how it is built
- **Date:** 2026-12-29
- **Builds on:** [ADR 0037](0037-drivers-that-stay.md), [ADR 0038](0038-shared-drivers.md), [ADR 0054](0054-drivers-from-a-signed-list.md), [ADR 0063](0063-cameras.md)

## Context

Everything that a person plugged in appeared in the view **Devices**, because at first nobody knows what it is. A webcam was there with its driver, next to the microcontrollers that a person had paired. **Hardware** in Setup listed the same webcam and could only start a driver for it. So one thing had two places, and each knew half of it. The maintainer said "Das drifted und gehört besser getrennt. Die Webcam ist Hardware.", in English: this drifts apart and is better separated, the webcam is hardware.

## Decision

**What this PC uses itself is hardware.** Everything that is built into this PC or plugged into it is under **Hardware** in Setup. All that a person can do with it is there too: open a camera, look for a driver, load, build, start, share and remove one.

**What runs EvolOS Embedded is a device.** The view **Devices** has the microcontrollers that are plugged in and can be paired, those that are paired, and the units. It says nothing about drivers.

**Each part of the PC is there once.** Under Hardware, the parts without a driver of EvolOS and the cameras come first, in one list, those at USB before those that are built in. Each says how it is connected and whether it has a driver. Then come the drivers that a person keeps for parts that are not there now. The report below leaves out what already stands above it.

**A driver can be built for each part in this list,** also for a camera that EvolOS can open. Whether its picture comes is known only after a try, and without this a camera that stays dark would lead nowhere.

**A microcontroller is in both.** For the PC it is a serial port, for the person it is a device with a name. Neither view offers what the other one does.

## Alternatives

- **Everything under Devices.** A person who misses a driver looks for it in the settings, as they know it from other systems.
- **One list for both.** A paired device is often at another place in the house and not at this PC. It has functions and no driver.
- **Devices links to Hardware.** Two places would again show the same thing.

## Consequences

- `show hardware` leads to everything about drivers, `show devices` does not any more.
- The code for drivers moved from `views/devices` to [`views/setup/src/drivers.rs`](../../views/setup/src/drivers.rs) and the files next to it. The two views do not know each other.
