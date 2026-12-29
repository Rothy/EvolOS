# ADR 0063: One driver for USB cameras, and a camera is on only while a person looks

- **Status:** Proposed. The maintainer asked for it on 2026-12-29 and has not reviewed how it is built
- **Date:** 2026-12-29
- **Builds on:** [ADR 0033](0033-drivers-built-on-evolos.md), [ADR 0034](0034-views-that-stay.md), [ADR 0036](0036-web-pages-as-views.md), [ADR 0062](0062-reviewer-for-drivers.md)

## Context

The maintainer tried to build a driver for a webcam in the [workshop](0062-reviewer-for-drivers.md). It ended with the answer that EvolOS cannot receive the picture. They want a base that fits all of them:

> "Also Webcams gibt es viele, aber baue mal was an was alle dann brauchen und nutzen können, damit die KI selbst nur noch bisschen was machen muss."

In English: there are many webcams, so build what all of them need, and leave only a little for the AI.

Two things were missing. Most webcams send through isochronous endpoints: the USB controller reserves time for them, nothing is sent again, and there are up to 8000 packets per second. And there was no place for a picture to go. Most webcams of today follow one standard, the USB Video Class (UVC).

## Decision

**The USB cell receives streams for a driver.** A driver with a device on loan asks for a stream from one endpoint of one setting. The packets land in memory that the USB cell shares with it and that it can only read. It gets one message for many packets and hands each part of the memory back. The controller reserves the bandwidth when the stream starts and frees it when the stream or the driver ends. Cameras with bulk endpoints use the same messages.

**One driver knows the standard,** [`drivers/usb/camera`](../../drivers/usb/camera): UVC 1.0, 1.1 and 1.5 with YUY2, NV12 and JPEG. What all cameras share is separate from what one can do differently. That difference is a small trait in [`model.rs`](../../drivers/usb/camera/src/model.rs): which modes there are, how to start one, and where a picture begins and ends. A camera with a quirk needs its numbers there and the few functions that differ.

**The interface for cameras does not know USB.** [`camera.rs`](../../sdk/protocol/src/camera.rs) has a list of modes, one picture in shared memory and the order for the next one. Whoever shows the picture asks for each one, so a slow viewer loses pictures and nothing piles up. A program from the workshop or a camera with another connection can offer the same.

**Two small cells.** The driver has the camera on loan and nothing else. It never looks into a JPEG. The [viewer](../../views/camera) decodes and draws, and has no rights at all. A camera that sends a harmful picture reaches a cell without rights. The kernel did not change.

**A camera is on only while a person sees it.** It is off until a person opens it from the list of the hardware or with a sentence in the chat. If a model wants to open it, EvolOS asks the person first, each time. The header says that it is on. Leaving the view ends both cells, and with them the stream. The picture is stored nowhere, and it goes to no model and not into the network.

**JPEG comes from [`zune-jpeg`](https://crates.io/crates/zune-jpeg).** It works without the standard library and without `unsafe`, and its license fits. Cameras often leave out the Huffman tables, and it then takes the usual ones.

## Alternatives

- **A program from the workshop for each camera.** The interpreter cannot follow thousands of packets per second, and every person would pay for the same standard again.
- **The driver decodes the pictures itself.** That saves one cell, but then the code that reads data from outside also holds the device.
- **Every packet as a message.** At 8000 packets per second, the messages would cost more than the picture.
- **H.264 and other formats of UVC 1.5.** They need a large decoder, and nearly all cameras also offer JPEG or YUY2.

## Consequences

- **Not tried with a real camera.** The tests use a [camera in Python](../../tests/qemu/fake_camera.py) that QEMU connects through `usb-redir`, once with an isochronous and once with a bulk endpoint. It was written together with the driver and can share its mistakes.
- **No sound.** The microphone of a webcam belongs to another class. The streams of the USB cell are ready for it, the rest is missing.
- **The workshop cannot use streams yet.** Its language lacks two calls: one that starts a stream and lets the shared part of this driver put the pictures together, and one that hands a picture to the viewer. After that, its [list of limits](../../services/workshop/src/limits.md) has to change, because it still says that EvolOS has no camera.
- EvolOS chooses the mode. There is no choice of size, brightness or focus yet.
- One camera can be open at a time.
- The descriptors of a device count only up to 4096 bytes. A camera with more loses the modes at the end.
