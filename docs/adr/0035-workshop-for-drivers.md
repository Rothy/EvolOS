# ADR 0035: The workshop for drivers

- **Status:** Accepted, changed in part by [ADR 0062](0062-reviewer-for-drivers.md): one question instead of an approval for each step, and a reviewer
- **Date:** 2026-12-27
- **Builds on:** [ADR 0033](0033-drivers-built-on-evolos.md), [ADR 0017](0017-drivers-from-the-internet.md), [ADR 0014](0014-stronger-models-in-the-home-network.md)

## Context

ADR 0033 says which steps lead from a device to its driver, and which cell may do what. Building the first version for devices behind USB raised questions that it leaves open. In some places we chose another way.

## Decision

**The USB cell lends one device.** Only a device that nothing in EvolOS uses can be lent, and each one to a single driver. The port is reset before each try, so a driver never starts with what the last one left behind. The driver sees the endpoints of its device and has no way to name another one.

**The locks are in the USB cell and not in the interpreter,** which ADR 0033 had planned. The interpreter runs the program of a model, so what it checks counts less than what the owner of the hardware checks. Standard requests can only read, and the interface for new firmware is closed. Nobody can judge the requests that a manufacturer made up. The page says so before the person agrees.

**A driver on trial offers nothing to EvolOS.** It can work with its device and write a log. A driver that offered a keyboard could press the keys that agree to the next step.

**The chat carries the questions to the model.** The workshop reaches no model, as ADR 0033 wants. The chat sends one question at a time, and only when the model is free. The question is not part of the conversation. A small model on this PC never gets one, because its driver would waste the time of the person.

**The person sees the price before it is due.** Each page with a question names the model and about how many tokens it gets. The person chooses one, three or five corrections. After that, nothing goes to the model until the person allows more. Since [ADR 0062](0062-reviewer-for-drivers.md), one yes counts for the whole way, with three corrections at most.

**Sources are files of FreeBSD or one file of the person.** The model names files below `sys/dev/`, the person agrees, and EvolOS loads them from GitHub. Documents of the person are in `EVOLOS/SOURCE.TXT` on the stick. A file whose license is GPL-2.0-only is refused. EvolOS compares the numbers in the program with the documents and lists those that it does not find there. Since [ADR 0062](0062-reviewer-for-drivers.md), the files of FreeBSD are a help and no condition, and there is no file of the person any more.

**The person who reads the description is the second source.** The rules for drivers want a check against one. EvolOS has no second document by itself, so the page asks the person to compare the numbers. Since [ADR 0062](0062-reviewer-for-drivers.md), a reviewer does this, and the person does not have to read the description.

**During a try, somebody watches.** Closing the page ends the driver, until [ADR 0062](0062-reviewer-for-drivers.md) changed that. When the person says that it works, [EvolOS keeps it](0037-drivers-that-stay.md).

## Alternatives

- **Rights for the workshop to reach the model itself.** It would then hold the documents, the program and a way out, and the user could not see its questions wait behind their own.
- **Lending devices that EvolOS uses in part,** such as a headset with buttons. Two drivers would then share one device, and a reset by one would disturb the other.
- **A field where the person describes what is wrong.** It would help the model. The log and one button come first, until we know what people want to say. ADR 0062 added the field.

## Consequences

- The search covers the drivers that came with this EvolOS. A catalog of drivers by others comes with sharing and signed lists.
- Devices that need another setting of an interface, or endpoints for sound and video, do not work yet.
- The test uses the card reader of QEMU and answers that we wrote. ADR 0062 tells what a real model did. For which devices it works, only use can show.
