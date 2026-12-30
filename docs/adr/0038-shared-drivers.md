# ADR 0038: A driver is shared like a view, as four files

- **Status:** Accepted
- **Date:** 2026-12-27
- **Builds on:** [ADR 0024](0024-sharing.md), [ADR 0033](0033-drivers-built-on-evolos.md), [ADR 0035](0035-workshop-for-drivers.md)

## Context

The [workshop](0035-workshop-for-drivers.md) ends with a program that works with one device on one PC. Others with the same device should not have to build it again. [ADR 0024](0024-sharing.md) has a way for views, from a button to a pull request in the name of the person. A driver differs in two points. It needs its sources, and it can harm hardware.

## Decision

**A driver takes the way of the views.** `sharing` writes an issue in the name of the person, and the same workflow makes a pull request of it. The issue starts with a marker of its own, `<!-- evolos:driver:1 -->`. Nothing new holds a key, and no new place on the internet is needed.

**It is always the same four files:** `driver.toml`, `program.js`, `SOURCES.md` and `REPORT.md`. The chat gives `sharing` what the workshop found out, and not finished files. One small library, [`driver-files`](../../sdk/driver-files), writes them. The chat uses it to show the files before anything is sent, so both are the same letter by letter.

**The report names the device and not the PC.** It has the ids and the name of the device, the version of EvolOS and what the person said. A serial number, the name of the PC, an address or the log have no field in the message.

**Only a person makes a driver "tested".** The status comes from the button "Works" and from nothing else. Without it, `driver.toml` says `untested` and the report says so too. The workflow refuses a driver whose two files disagree.

**Nothing is changed or cut silently.** A program with letters that nobody can see is refused, because without them it would be another program than the one the person tried. In all other texts, these letters are taken out before the person sees them. A file that is too large is refused as a whole.

**The workflow reads the driver and never runs it.** `driver.toml` must be exactly what EvolOS writes, so a driver cannot ask for another right or another device. The interpreter reads the program, and it may use only `time`, `log` and `usb`. `SOURCES.md` must say how the driver was made: from which documents, or from what the model knows ([ADR 0062](0062-reviewer-for-drivers.md)). What the issue says never becomes part of a command.

**The folder is `drivers/usb/NAME`,** and the name comes from the device. If the name is taken, the number of the issue is added. The folder has no crate, because there is nothing to compile.

**A maintainer decides, and GitHub has no key to sign with.** The pull request brings a list of what to check, first the report, the numbers and the license of the sources. A merged driver reaches other PCs through the [signed list](0054-drivers-from-a-signed-list.md).

**Accept and rebuild instead of refuse.** Work that is useful but does not fit is merged and then rebuilt, so the person stays its author. On 2026-12-30 the maintainer said about others who share: "schön wäre es für andere einen PR anzunehmen und ihn dann komplett umzubauen" (it would be nice for others to accept a pull request and then rebuild it completely). The [guide](../../drivers/README.md#a-driver-shared-from-evolos) says how, for a device that already has a driver. What is unsafe or breaks a license is still refused, because a merge stays in the history.

## Alternatives

- **Sending finished files from the chat.** The message would be simpler, but `sharing` would have to believe that they fit together.
- **Running the driver in the workflow.** There is no device, so it would show nothing, and it would run the program of a stranger.
- **Refusing drivers that nobody confirmed.** Somebody else may have the device and the patience. The pull request says that it stays open until a person has tried it.

## Consequences

- "Tested" is the word of a person who signed for it. No machine can check it.
- EvolOS asks right after the person said that it works, because the device is still at hand then. Under [Hardware](0072-hardware-and-devices.md), a button does the same later. Only a driver that EvolOS keeps can be shared from there, so all of them are confirmed.
- The question lists the four files and opens each one. With "Always", nothing is asked, unless a file looks like it has something personal in it.
- A merged driver is no part of EvolOS. People load it from the signed list.
