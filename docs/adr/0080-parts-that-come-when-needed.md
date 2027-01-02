# ADR 0080: Parts come when somebody needs them

- **Status:** Accepted. The maintainer decided on 2026-12-31 what a person sees and that the AI can do it too. How it works inside is a proposal. [Step 1 is built](#what-is-built) and works in QEMU, but nobody has tried it on a real PC yet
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

**Removing ends the cells and takes the entry out of the menu.** What a person made with the part stays saved, and the question says so. After a new installation it is there again. The question also says what stops, such as the music that plays now. If another part needs this one, the question names both.

**A part ends what it has running before its cell ends.** The manager asks it first and gives it a short time. Example: a pump is "on for 10 minutes", and somebody removes Automation. Automation switches the pump off, and names a device that it cannot reach. Otherwise the pump would run until somebody notices.

**The table distinguishes what a part needs from what it can use.** Automation needs Devices, also without any device, because it reaches the other computers of the unit through it. Whoever removes Devices also removes Automation. But Tasks is optional for Automation, so removing Tasks does not remove Automation. Then it only makes no tasks.

**The base notices hardware that a part is for.** The table names this kind of hardware, and the base says that something of this kind is here. Otherwise nobody could offer the part: today only the cell `devices` hears of a board that is plugged in, because the serial ports of `usb` go to it alone.

**Nobody loses anything with the update that brings this.** A PC that had all parts keeps them and can remove them. A new stick starts with the base.

**The stick carries all parts, but does not load them.** So they can be installed without a network. An EvolOS on a disk takes over what was chosen.

## Order

Each step goes to `main` alone and leaves EvolOS working.

1. **The player as the proof.** The table, the choice saved on the stick, the state "not installed" in the manager, the section Install, the entry in the menu, and the offer after "play music". The file is still loaded at the start, but its cell does not run.
2. **The AI:** the value for each part, the card, and the topic in the handbook made from the table.
3. **Files:** the boot loader leaves out what is not installed, and an update does not fetch it. Installing takes the file from the stick or from GitHub.
4. **Upcycling, then the workshop, web pages, camera and sharing.** Upcycling has the largest heap.
5. **Tasks, Automation, Devices and operating other computers.** They depend on each other, so they come last. Operating another computer and being operated both need Devices: only `devices` may ask for the cell `remote`, and the session ends without it.

Free memory and the number of running cells are measured before and after step 1. If the chat needs special cases for the player that the next part cannot use, the design is changed before step 4.

## What is built

Step 1, for Music.

- **The table** is [`sdk/system-parts`](../../sdk/system-parts/src/lib.rs). It has all ten parts with their cells, their files, what they need and use, and the hardware that leads to them. A part without a `choice` cannot be removed yet, and nothing offers that. Tests of the manager fail if a cell is nowhere in the table or twice, if a part cannot work without another one that the table does not name, and if a needed cell of the base could be removed.
- **The choice is a setting** with the name `part.music` and the value `installed` or `removed`. An older version skips this line and has all parts, so a trial can go back.
- **Old or new:** if anything was saved before and there is no choice, EvolOS keeps the part. If nothing was saved, it starts without. As soon as something is on the stick, it also saves `removed` there, so the next start does not take it for an old one. An old EvolOS gets no new line until somebody chooses.
- **The chat tells the manager,** because it has the settings and may already end cells. Until then, the cell is "not installed", so it does not start and disappear again. The manager starts and ends it without a restart. A trial does not wait for it.
- **Setup has the section Install** with the sentence, the size from the signed list, the state and one button for each part that somebody can remove.
- **The menu and "play music"** ask the same table. After the yes, EvolOS does what the person asked for.

The next parts need no other way for this. Each one adds its texts to the table. If its view keeps something in the program of the chat, such as the song that is open, it has to forget that in [`parts.rs`](../../views/chat/src/parts.rs). For the end of what a part has running, there is only "at once" so far, which is enough for the music.

What is missing in this step:

- The free memory with and without the player is not measured yet. In QEMU, 23 cells start on a new stick, and 24 on one that keeps the player.
- "Play" with the name of a song goes to the model as long as the player is not installed, because nobody knows then which songs there are.
- An EvolOS on whose stick nothing was ever saved counts as new after the update.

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

- How the boot loader gets the choice from step 3 on. It is among the [settings](0015-save-on-the-stick.md), which `storage` reads long after the start, and a new EvolOS has none.
- **What happens if a PC of a unit removes Devices?** It may keep the list for all, and whoever operates it from afar locks everybody out. Proposal: the question says so, the list goes to another manager first, and nobody can remove Devices from another computer. The maintainer decides.
- **How does a new stick join a unit without Devices?** Joining is meant to be the only hurdle for operating other computers. Proposal: "Join" is reachable in the base and brings the part along. The maintainer decides.
- How a new file gets into the place of the version that runs. [Until now](0049-updates.md), only the other place is ever written.
- Parts from other publishers, and deleting the data of a removed part.
- Views as programs of their own.
