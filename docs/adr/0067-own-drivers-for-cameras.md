# ADR 0067: A driver for a camera says only what is special about it

- **Status:** Proposed. The maintainer asked for it on 2026-12-29 and has not reviewed how it is built
- **Date:** 2026-12-29
- **Builds on:** [ADR 0037](0037-drivers-that-stay.md), [ADR 0062](0062-reviewer-for-drivers.md), [ADR 0063](0063-cameras.md)

## Context

[ADR 0063](0063-cameras.md) gave EvolOS one driver for all cameras that follow the standard. The maintainer wanted more than that: a base that all cameras can use, "damit die KI selbst nur noch bisschen was machen muss", in English: so that only a little is left for the AI.

A camera that does not follow the standard still had no way. A program from the [workshop](0062-reviewer-for-drivers.md) could not receive its packets, and an interpreter is too slow for thousands of them per second. Most of these cameras differ from the standard in two things only: the requests that switch them on, and the few bytes in front of each packet.

## Decision

**The program describes, EvolOS does the work.** A program for a USB device gets the ability `camera`. It lists the modes of the camera, sends the requests that switch it on and off, and returns a description: which endpoint, how long the head of a packet is, and which mark ends a picture. The [example](../../services/workshop/src/camera.js) has 31 lines. The program never sees a packet.

**The same code as for the standard.** The cell of the driver uses the library of [`drivers/usb/camera`](../../drivers/usb/camera): the memory for the stream, isochronous and bulk packets, making the pictures, patience and the way to the viewer. Such a program is one more [`Model`](../../drivers/usb/camera/src/model.rs) next to UVC. The kernel, the USB cell and the messages between the cells did not change.

**The driver on loan serves the viewer.** If a person opens a camera, the manager looks who has it on loan. If that is a driver of the person, its cell gets the connection to the viewer. Otherwise the driver for the standard starts as before. The program gets no new right: it has one USB device and no network, no disk and no window.

**The try finds the mistake.** A model cannot see a picture, and a person should not have to describe a wrong one. So the try switches the camera on until the first whole picture has come, at most for four seconds. Nobody sees or stores this picture. If none comes, the log says how many packets came, how they begin and how long the pictures were, and the model corrects its description from that. The view then shows **Open camera**, and the person says whether it works.

**On only while a person looks** also holds here, except for the moment of the try, to which the person said yes. EvolOS ends the stream itself. Switching off the camera is the part of the program, and the reviewer checks it.

**Only devices that can be such a camera get the rules for it.** The model reads them if an interface has the class for video or the one that only the manufacturer knows. A standard camera needs no model.

## Alternatives

- **The program gets the packets.** It would be free to do anything, but the interpreter cannot follow, and each model would write the same difficult part again.
- **The camera cell runs the program.** Then two cells would have an interpreter, and the try would run in another cell than the driver later.
- **A new message to open an own camera.** It is not needed, because the manager knows which cell has the device.
- **A driver in Rust for each camera.** It stays possible, but a person cannot build one in EvolOS.

## Consequences

- **Not tried with a real camera.** The test uses a [camera in Python](../../tests/qemu/fake_odd_camera.py) with requests and packets that we made up.
- **The camera has to send YUY2, NV12 or JPEG.** Many old webcams send raw data of the sensor (Bayer) or a compression of their own. EvolOS cannot show these yet, and the model is told to say so.
- Every driver from the workshop can now use up to 30 MiB of memory instead of 16. It takes the memory for pictures only when a camera is opened or tried.
- A driver with `camera` needs interface 2 of the [signed list](0054-drivers-from-a-signed-list.md), so an older EvolOS does not load it.
- There is no sound, and one camera can be open at a time, as in ADR 0063.
