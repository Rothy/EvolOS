# ADR 0082: Robots are a body, a goal and a controller

- **Status:** Accepted by the maintainer on 2027-01-01. Nothing of it is built yet
- **Date:** 2027-01-01
- **Builds on:** [ADR 0029](0029-evolos-embedded.md), [ADR 0046](0046-desired-and-reported.md), [ADR 0052](0052-automation.md), [ADR 0056](0056-automation-beside-devices.md), [ADR 0079](0079-the-ai-can-do-what-a-person-can.md), [ADR 0080](0080-parts-that-come-when-needed.md)

## Context

Whoever wants to build a robot today puts together a board, a firmware, a library for the motors, an app for driving and a tool for settings. Each is a project of its own. Large autopilots exist, such as [ArduPilot](https://ardupilot.org) and [PX4](https://px4.io). They work well, and they want to fit every vehicle and every board, so they have hundreds of settings.

The maintainer wants robots and drones to be much simpler, with one architecture that is thought through instead of many single projects. A person says what they want to build and what they have, and the AI helps to build it. Finished views can be used and come from the community too. On 2027-01-01 the maintainer decided against building on ArduPilot or PX4, because they are too large and too complex, and for a flight controller of our own.

EvolOS has much of this already:

| A robot needs | What exists |
|---|---|
| To know what is connected | [Parts on a bus](0031-parts-on-a-bus.md) are found, the rest is described as data |
| The wish apart from what really happened | [Desired and reported state](0046-desired-and-reported.md) |
| To work without a PC and a network | Rules that the device runs |
| A safe start | Each output goes to its safe state after a start or a crash |
| New firmware without a cable | [Signed updates](0028-updates-for-devices.md) that go back |
| Consent | Motors need their own one, and a second question that names the danger |
| An AI that leads somebody through building | The way for [old devices](0071-one-helper-for-old-devices.md): photos, one question at a time, measure, try |
| A surface that anybody can build | [Views in parts](0026-views-in-parts.md) that people share |

Four things are missing: outputs with a value, wishes that run out, a description of a whole body, and a controller for flying.

## Decision

### Robots are a strand of their own and use EvolOS Embedded

EvolOS Embedded stays the small base for every microcontroller. Robots use it in the same way as Places and Upcycling do. What only a robot needs does not go into the base.

On a PC, Robots is a [part](0080-parts-that-come-when-needed.md) that a person installs when they need it. There are no new product names. Names such as "Motion Core" or "Mission Engine" would promise separate systems.

### Three layers, divided by time

| Layer | Has to react within | Where | What it does |
|---|---|---|---|
| **Controller** | Milliseconds | On the robot, always | Keeps speed, angle and balance. Stops by itself |
| **Goal** | Tenths of a second to seconds | On the robot, or from EvolOS | "Drive forward", "turn to 90 degrees", "go to this place" |
| **Purpose** | As long as it takes | A person, with the AI | "Look whether the gate is closed" |

**Nothing above the controller is needed for safety.** Wi-Fi, EvolOS and the AI can fail at any moment, and the robot then stops or does what its controller has for this case. The AI gives goals and never controls motors.

### A body is data

The [description of a board](0029-evolos-embedded.md) says what is on which pin. A **body** adds what these parts are together: two driven wheels 15 cm apart, a wheel that steers, a slide from 0 to 80 cm. It also has the limits: the highest speed, the range, and which side is the front.

There are few kinds of bodies, and each one has fixed and tested code for its controller:

1. **One axis:** a slide, an awning, a turntable, a camera that pans. Two of them together are pan and tilt.
2. **Two sides:** two wheels or two tracks. A boat with two propellers counts as well.
3. **Steering:** a car, or a boat with a rudder.
4. **Four rotors:** a small drone in the shape of an X.

What fits none of them is not supported, until somebody adds a kind with its controller and its tests. There is no kind for everything.

### One small contract for everything that moves

Each body offers only what it can do. A view and the AI ask for that and not for the kind of vehicle:

| Ability | Example |
|---|---|
| `drive` | Forward with 0.3 m/s, turn with 20 degrees per second |
| `move to` | The slide to 40 cm, the camera to 90 degrees |
| `go to` | A place, only with a body that knows where it is |
| `stop` | Every body has it |

It is the desired state of [ADR 0046](0046-desired-and-reported.md) with two additions:

- **A wish to move runs out.** It holds for a short time, such as half a second, and has to be renewed. If nobody renews it, the robot stops. ADR 0046 left this open, because a light does not need it.
- **Stop always wins.** It comes before every goal, rule and person, needs no right except to observe, and stays until somebody at the robot or with the right to control ends it. A button at the robot does the same without EvolOS.

### A small flight controller of our own

**It can do little, and that well.** It flies one shape, four rotors as an X, small and light. No planes, no helicopters, no six rotors. So it needs few settings, and EvolOS knows nearly all of them from the body.

**It is possible in this size.** [Flix](https://github.com/okalachev/flix) flies on an ESP32 with about 2000 lines. [esp-fc](https://github.com/rtlopez/esp-fc), [madflight](https://github.com/qqqlab/madflight) and [ESP-Drone](https://github.com/espressif/esp-drone) by Espressif also run on these chips. What they do not have is somebody who leads a beginner from the parts to the first flight.

**We learn from tested code and do not write it from memory.** The rules are the same as for [drivers](../../drivers/README.md#rules-for-drivers-written-with-an-ai): each part names its source. esp-fc and madflight are under MIT, ESP-Drone is under GPL-3.0. Flix names no license that GitHub recognizes, so nobody takes code from it before that is clear.

**One drone is the reference.** Everybody who develops has the same one, so a mistake can be found by others. The proposal is a small finished drone with an open design, such as the [M5Stack StampFly](https://docs.m5stack.com/en/app/Stamp%20Fly): an ESP32-S3, motion sensor, height sensors, and about 37 grams. Own builds come after it.

**It grows in stages,** and each one has to work before the next begins:

| Stage | What it can do | Needs |
|---|---|---|
| 1 | Stays level by itself, a person steers | Motion sensor |
| 2 | Keeps its height, starts and lands at one press | Distance to the ground |
| 3 | Stays in its place indoors | A sensor that sees the ground move |
| 4 | Flies to a place outdoors and comes back | Satellites and a compass |

**Flying has rules of its own:**

- The flight controller has its own core of the chip and a fixed beat. Wi-Fi, screen and updates never delay it. Therefore it needs an ESP32 or an ESP32-S3. The ESP32-C3 has one core and no unit for decimal numbers.
- If the connection ends, it does not just stop, because then it would fall. It stays level and goes down slowly. Stop has two steps: **land**, and **motors off**.
- It does not start if the battery is low, a sensor is silent or it does not stand level.
- Every start needs a yes of a person who can see the drone. An automation or the AI never does that alone.
- No updates and no changes of settings in the air.
- The rules for flying differ from country to country. EvolOS says so and does not claim to know them all.

**Nobody has to fly to test it.** The same code flies in a simulation on a PC, with wind, a weak motor and a sensor that fails. The simulation runs in our tests, before anything reaches a real drone.

### The AI builds it with the person

1. **What should it do?** One sentence, such as "a small car that I can drive through the garden".
2. **What do you have?** Plug it in, show a photo or write it down. EvolOS recognizes what it can, and says what is proven and what is a guess.
3. **A plan that fits.** What is missing, as few parts as possible, and a drawing of the wires.
4. **Fixed code checks the plan,** not the AI: voltage, current, pins, whether the battery can feed the motors, and what holds a motor still while the board starts. If it does not know a value, it says so and asks for the data sheet.
5. **Build and try one thing after the other,** first with the wheels in the air: does this motor turn, is that forward, does it stop?
6. **The body is saved,** and a view that fits is offered.

If no AI is there, finished builds work in the same way: a list of parts, the drawing, the description and the steps for trying.

### Views fit what a body can do

A view names the abilities that it needs, such as `drive` and `stop`. So one view for driving works with a car, a tracked vehicle and a boat. People build, change and share views as today. **Each view that moves something shows Stop,** and EvolOS draws it, not the view.

**What people share is the whole build:** parts, drawing, body, steps and views. It contains no program for the microcontroller. So nobody runs code of others next to a motor.

## Alternatives

- **ArduPilot or PX4 as the base.** They fit nearly every vehicle, and that is why they are hard to set up. ArduPilot also [calls its version for the ESP32 experimental](https://ardupilot.org/dev/docs/esp32-autopilot.html), and it would replace EvolOS Embedded on the board, with its pairing, rights and updates. Somebody from the community can connect one with an [adapter](0056-automation-beside-devices.md) for its protocol [MAVLink](https://mavlink.io).
- **Taking over one of the small flight controllers as it is.** Faster at first. But it would be a second firmware in C++ with its own settings, next to ours.
- **No flying at all.** Less risk and work. But many people come to robots because of drones.
- **ROS 2.** The usual system for research robots. It expects a complete Linux on the robot and a lot of knowledge. An adapter can follow.
- **One controller for everything that moves.** The goal, the limits and stop are the same everywhere. How to keep a drone in the air and how to move an awning have almost nothing in common.
- **Put it into EvolOS Embedded.** Then each thermometer would carry code for motors.
- **Put it into Automation.** An automation can use a robot like any other thing. But building and driving one are not automations.

## Consequences

- EvolOS Embedded gets outputs with a value and wishes that run out. Lamps, fans and valves need the first one too.
- Each kind of body needs real hardware for its tests. QEMU and the tests on a PC show only the logic.
- We are responsible for a controller whose mistakes let something fall. Small and light drones keep the damage small, and large ones are not supported.
- EvolOS Embedded has to run on the ESP32-S3.
- The simulation is work of its own, and it is never exactly like a real drone.
- Until somebody has flown it, nobody may say that EvolOS can fly.
- A chain of Wi-Fi is too slow and unreliable for anything that keeps a robot from falling or crashing. Therefore the controller is always on the robot.

## Not part of this

- **Weapons,** and anything that is meant to hurt or to follow people
- **Robots that carry people or work next to them without a guard.** EvolOS is no certified control.
- Bodies that change, such as a car that flies
- Large or heavy drones, and flying above people
- Learning by trial (reinforcement learning). Usual controllers solve the first bodies with less effort, and people can understand them. It stays an idea.

## Open

- How far a body of EvolOS Embedded can find its way without satellites, with encoders and a motion sensor
- Whether the live picture of a camera on the robot comes over Wi-Fi fast enough for driving. It needs a camera chip that EvolOS Embedded does not support yet.
- Whether a stop needs a radio of its own for larger vehicles
- From which weight on EvolOS refuses to fly a body
- How a person steers: Wi-Fi with a phone or a gamepad at the PC is easy, a remote control with its own radio is faster and reaches farther
- Which version of the reference drone: the first StampFly is no longer made, and it has to be checked which sensors its successor has
