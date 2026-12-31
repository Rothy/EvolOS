# ADR 0080: Parts come when somebody needs them

- **Status:** Accepted. The maintainer decided on 2026-12-31 what a person sees and that the AI can do it too. How it works inside is a proposal. Nothing of it is built yet
- **Date:** 2026-12-31
- **Builds on:** [ADR 0049](0049-updates.md), [ADR 0054](0054-drivers-from-a-signed-list.md), [ADR 0079](0079-the-ai-can-do-what-a-person-can.md)

## Context

The [README](../../README.md) promises a small core and only what this device is for. But device management, Automation, tasks, the workshop, the analysis, the player and the web start on every PC, also where nobody uses them. Seven of these cells alone reserve 112 MB for their heaps. The menu shows Tasks, Music, Devices and Automation to everybody. Each new part makes EvolOS larger for all.

The maintainer asked for a small base. The rest is not active and can be installed and removed, in Setup and by the AI.

## Decision

**The base is what a PC cannot do without.** A part belongs to it only if, without it, this PC cannot start, show something and take input, answer with a model, save, go online, or safely get, check and remove another part.

| | What |
|---|---|
| Base | Kernel, manager, screen, input, chat with Setup, model and its library, storage, keys, network, clock, updates, and views that the model builds |
| Comes with the hardware | Drivers, with Wi-Fi and its firmware on every stick and in every installation, and sound |
| Parts | Music, Tasks, Devices, Automation, Upcycling, Workshop, Web pages, Camera, Sharing, and operating other computers |

**Setup has a section Install.** It shows every part with one sentence, its size, and whether it is on this PC. A part that is not there has **Install**, the others have **Remove**. Installing also starts it. There is no second switch for "active".

**Mostly, nobody has to look there.** Whoever says "play music" without the player gets the offer to install it. Afterwards EvolOS does what they asked for. A device that needs a part leads to the same offer.

**The AI knows the same list and can do the same.** Whether a part is here is a value in the sense of ADR 0079. The AI can read it, and propose to install or remove a part. A person says yes on a card each time. For a part that is not here, the AI says that EvolOS can add it, and never that EvolOS cannot do it.

**There is one table of the parts.** Setup, the menu, the manager and what the AI reads are made from it. For each part it names the sentence, the cells, the files, the entry in the menu and the other parts it needs. A test fails if a cell is neither in the base nor in a part.

**The signed list of the version is the catalog.** It already names each file with its size and SHA-256, and each file is a download of its own in the release on GitHub. So the parts need no second list and no second signature. They have no versions of their own either: a part always fits the EvolOS that runs. Setup can show the list without a network, and GitHub hears of a part only after a yes. A part that is new in a later version appears when EvolOS [looks for updates](0049-updates.md), with the same three settings.

**The manager checks and starts it.** `updates` fetches the file from the release of the running version, unless it is already on the stick. The manager compares it with the signed list. A part gets the rights in its manifest and no others.

**"Not installed" is no fault.** Such a cell is not started, does not count as failed and cannot make the trial of a version fail. An update fetches only the base and the installed parts.

**Removing ends the cells and takes the entry out of the menu.** What a person made with the part stays saved, and the question says so. After a new installation it is there again. If another part needs this one, the question names both.

**Nobody loses anything with the update that brings this.** A PC that had all parts keeps them and can remove them. A new stick starts with the base.

**The stick carries all parts, but does not load them.** So they can be installed without a network. An EvolOS on a disk takes over what was chosen.

## Order

Each step goes to `main` alone and leaves EvolOS working.

1. **The player as the proof.** The table, the choice saved on the stick, the state "not installed" in the manager, the section Install, the entry in the menu, and the offer after "play music". The file is still loaded at the start, but its cell does not run.
2. **The AI:** the value for each part, the card, and the topic in the handbook made from the table.
3. **Files:** the boot loader leaves out what is not installed, and an update does not fetch it. Installing takes the file from the stick or from GitHub.
4. **Upcycling, then the workshop, web pages, camera and sharing.** Upcycling has the largest heap.
5. **Tasks, Automation, Devices and operating other computers.** They depend on each other, so they come last.

Free memory and the number of running cells are measured before and after step 1. If the chat needs special cases for the player that the next part cannot use, the design is changed before step 4.

## Alternatives

- **Everything there, with switches in the settings.** Easier to build. But a person has to know names before they have a need, and everything stays loaded.
- **A store with a version for each part.** Parts could come out on their own. But the messages between cells change often, and nobody could test all the mixes.
- **A second signed list for the parts,** like the one for drivers. It would only repeat what the list of the version says. Parts from other publishers will need one.

## Consequences

- EvolOS starts with less memory in use, a shorter menu and fewer programs that somebody could attack.
- There are more combinations. Tests cover the base alone, each part alone with what it needs, and everything together.
- The views of the parts are still inside the program of the chat. It does not get smaller until they have programs of their own.
- Whoever builds a new part adds it to the table. It is not part of the base unless it passes the rule above.

## Open

- Where the choice is saved. The boot loader has to read it from step 3 on, before any cell runs.
- How a new file gets into the place of the version that runs. [Until now](0049-updates.md), only the other place is ever written.
- Parts from other publishers, and deleting the data of a removed part.
- Views as programs of their own.
