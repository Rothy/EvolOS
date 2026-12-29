# ADR 0033: Every EvolOS can build a driver and contribute it

- **Status:** Accepted
- **Date:** 2026-12-26
- **Builds on:** [ADR 0007](0007-use-proposes-people-decide.md), [ADR 0017](0017-drivers-from-the-internet.md), [ADR 0024](0024-sharing.md), [ADR 0026](0026-views-in-parts.md)

## Context

A few maintainers cannot own every device. The person who has a device without a driver sits in front of the only PC where it can be tested. With a strong model, that PC should be able to develop the driver, and everybody with the same device should get it.

Our drivers are Rust programs, and EvolOS has no compiler. The Rust compiler and LLVM are larger than all of EvolOS and need an operating system that offers much more than ours.

## Decision

**A driver can be written in the language of [processes](../../sdk/script/README.md).** EvolOS reads and runs it directly, so nothing has to be compiled. The text that a model writes on one PC is the same text that is reviewed, published and run on all others. It is a full driver of EvolOS and not a draft for a later one in Rust.

**Each such driver runs in a cell of its own.** The interpreter in it offers what a driver needs: the registers of its device, interrupts, memory that the device can reach, waiting, and the services from [`driver.toml`](../../drivers/README.md#drivertoml). It reaches no other device, no file and no network. If it hangs or fails, the cell ends and the device is reset.

**The kernel does not grow for this, and the cells stay small.** The kernel gets only what no cell can do, and each such addition needs its own reason. The rest is split by task:

| Cell | Does | Cannot |
|---|---|---|
| Driver, one for each device | Runs one program with the rights from its `driver.toml` | Reach another device, the network or files |
| `workshop` | Leads through the steps, holds the draft and the log of each try | Reach a device or start a cell |
| `manager` | Starts and ends the driver after the person agreed | Ask a model, read a document |

The model, the internet and sharing stay with the cells that have them today. All driver cells use the same small interpreter.

**EvolOS brings the workshop.** For a device without a driver it goes through these steps, and a person can look at each of them:

1. **Search.** The catalog may have a driver for the device or for its chip family.
2. **Sources.** The model gets the ids and what the device says about itself, our rules for drivers, a similar driver, and documents. Those come from fixed places in the internet, such as the source code of FreeBSD, or from a file that the person adds. Since [ADR 0062](0062-reviewer-for-drivers.md), a model can also work without them, from what it knows.
3. **Write.** The model first writes down how the device works, with the source of every constant, and then the program.
4. **Try.** After the yes of the person and a review, the driver starts. What it does and where it stops goes back to the model, which corrects it. It may do so three times.
5. **Confirm.** Only a person can say that the device works.
6. **Share.** The question from ADR 0024 follows. The program, `driver.toml`, `SOURCES.md` and the report of the test become a pull request in the name of the person.

**Writing to permanent memory, firmware, voltages or clocks stays locked** in the interpreter where it can know them, and forbidden by the rules everywhere else. For USB, [the cell of the controller](0035-workshop-for-drivers.md) locks them.

**A driver of somebody else needs a signed list,** as ADR 0017 says. A merged driver is in the list of a publisher, and the person in front of the PC agrees to it. A driver that was built on this PC only needs the approval of its person.

**The IOMMU comes first for devices that read and write memory by themselves.** Without it, a mistake in such a driver can overwrite anything in the PC. Devices behind USB do not need it, because the USB cell moves their data.

## Order

1. The language of processes, which the views need as well.
2. The interpreter as a driver cell, and one existing driver written again in it as a proof.
3. The workshop, with devices behind USB.
4. The IOMMU, and with it devices on PCI.
5. Sharing of drivers, then signed lists and installing drivers of others.
6. Translating the same programs to machine code on the PC, for devices that need more speed.

## Alternatives

- **The Rust compiler on EvolOS.** The largest port we could begin with, and each try would take long on an old PC. It stays possible later.
- **Building in GitHub Actions.** Each try would be a public upload, take minutes, and need the right to change a repository. An unfinished driver would be public before the person has agreed.
- **WebAssembly.** The model would still need a compiler. As the result of our own translation it is an option for step 6.

## Consequences

- Drivers for graphics and fast networks have to wait for step 6 or be written in Rust.
- What a model can build depends on public documents. Many devices have none.
- A strong model is needed. The small one on the PC can only search and explain.
- We test the workshop with faulty drivers and devices in QEMU. Whether a real device works, only people can report.
