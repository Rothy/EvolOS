# ADR 0049: EvolOS updates itself

- **Status:** Accepted
- **Date:** 2026-12-27
- **Builds on:** [ADR 0017](0017-drivers-from-the-internet.md), [ADR 0015](0015-save-on-the-stick.md), [ADR 0028](0028-updates-for-devices.md), [ADR 0047](0047-install-on-a-disk.md)

## Context

A new version of EvolOS means copying files onto the stick by hand. EvolOS should fetch it from GitHub instead, turned off, by hand or automatically, and mostly without a restart. A bad version, a cut of the power or a stolen account must not cost anybody their PC.

## Decision

**Three settings.** Off: EvolOS asks nobody. Manual, which is the default: EvolOS asks GitHub only when a person presses the button. Automatic: EvolOS looks once a day, fetches the new version and puts it in place. It never restarts the PC by itself.

**One signed list describes a version.** It has a number that only grows, the version, the messages that the cells speak, and the name, size and SHA-256 of each file. The maintainer signs it on their own PC with `ssh-keygen`. The `manager` checks it with the key it was built with and believes nobody else. The files come from the [releases of the project](https://github.com/Rothy/EvolOS/releases), but the signature decides, not the place. A build without a key gets no updates and says so.

**Only what changed is fetched.** The manager has the running version in memory. It compares each file with the list and asks only for the others.

**The new version lies beside the old one.** The stick has three places:

| Place | What is there |
|---|---|
| The folder `EVOLOS` | The version somebody copied onto the stick. No update touches it, so it is the last way back |
| `EVOLOS\SYSTEM\A.EVO` | A whole version in one file of a fixed size |
| `EVOLOS\SYSTEM\B.EVO` | The same, so that the running version is never overwritten |

The boot loader creates both files once with the help of the firmware, and only in builds that can get updates. Later, `storage` only overwrites the blocks inside the one that does not run. Folders and tables of the file system stay as they are, so a power cut can only spoil a version that nobody uses yet.

**A tiny first program chooses.** `BOOTX64.EFI` was the boot loader with the kernel. Now it is a program of its own that does one thing: it reads `CHOICE.DAT`, starts the version named there and goes to the next one if that fails. The kernel is `KERNEL.EFI`, a file like the others. The first program is never updated, because nothing could catch its mistakes.

**A new version starts on trial, once.** The first program writes down that the trial begins before it starts the version. Whatever happens then, the next start takes the old version. The new one stays when the screen, the chat, the storage and every other cell this PC needs have run for half a minute without a crash, and the screen and the chat still answer. Cells that a person opens say nothing about the version: web pages, made views, the installer, and drivers they try or built. If another cell gives up, or if that does not happen within five minutes, the manager restarts the PC. A cell that already failed in the old version may fail in the new one too. If the kernel stops with an error during the trial, it restarts by itself. A kernel that hangs completely needs a person who switches the PC off and on.

**Copied files win.** `CHOICE.DAT` remembers for which version in `EVOLOS` it was written. Whoever copies another one onto the stick gets exactly that one. Whoever deletes the folder `EVOLOS\SYSTEM` goes back to the copied version.

**An installed EvolOS updates itself the same way.** The [installer](0047-install-on-a-disk.md) copies all three places and `CHOICE.DAT` as they are, so the disk starts the version that ran from the stick. After that, "the stick" in this document means the disk EvolOS started from. While an installation runs, no version is written and no cell is replaced. An installation waits until the last part is written and a trial is over, and a download goes on after it.

**Without a restart, if every changed file is a cell that can be replaced.** The running system is always one whole version, never a mix. So one file that has to wait makes all of them wait. The messages between the cells have to be the same too. A cell that does not come up brings all the old ones back.

| Replaced while EvolOS runs | Why it can |
|---|---|
| `clock`, `library`, `updates`, `picker`, `network` and the drivers of network cards | They keep nothing that is not on the stick or comes back by itself. While a model is loading, they wait for it |
| `install` | It runs only during an installation, and nothing is replaced then |
| `chat`, and the programs for web pages and made views | Only while nobody uses the chat: no conversation, nothing typed, no page, no view and no settings open |
| `web` | It is the same program as `fetcher`, so both wait until no page is open |
| [`remote`](0073-operate-another-evolos.md) | It ends with its session, so a new version never has to replace it. The next session starts the new one. A new `network` ends a session, which can begin again at once |

| Waits for the next start | Why |
|---|---|
| Kernel, `manager` | They hold everything else |
| `display`, `usb`, `ps2` | The screen would go black and the keyboard would be gone for a moment |
| `storage`, `nvme` | They may be writing |
| `model`, `keys`, `sharing`, `devices`, `automate`, `workshop` and the drivers a person built | They hold a conversation, open keys, a sign-in, connections, open wishes or a driver at work |

The chat decides when: the manager asks it, and it answers as soon as nobody would lose anything. The version is already chosen for a trial at that point, so a restart before the answer starts it too.

The manager keeps the new programs in its memory until then, and the old ones until it ends. It can give no memory back, so it takes at most 32 MB this way after a start. A version with more than that waits for the next start.

If a replaced cell fails, all old programs come back, and EvolOS writes down that this version had its trial. Nothing tries it again by itself.

**Keys, settings, views and models are not part of a version.** No update touches the folder `SAVED`. A new version must be able to read what the old one saved. It must not change the form of it before the trial is over, because the old one may have to read it again.

## Alternatives

- **Replacing the files in `EVOLOS`.** Needs no new place, but a power cut in the middle leaves a mix of two versions.
- **Two folders with single files.** Easier to look at. But EvolOS would have to create files and folders while it runs, and each of these steps can be cut off.
- **Letting the firmware choose with its boot entries.** It would need no first program. But a stick moves between PCs, and the entries stay in one of them.
- **Replacing every cell that can be replaced and leaving the others for the next start.** More would be new at once. But nobody tests the mixes that come from it.
- **Asking GitHub every day by default.** More people would hear of a new version. But a PC that asks a server without being told to is a decision for the person who owns it.

## Consequences

- Most versions so far change the chat, the kernel or the messages. So many updates will need a restart at first. That gets better as the cells change more independently.
- The two places take 128 MB. A stick without that room works as before and gets no updates.
- A place holds 64 MB and never grows. The programs take less than half of it. `tools/build.py` refuses a version above 48 MB, so nobody publishes one that the sticks cannot take.
- A stick from before this version has the old first program. It needs the new files copied by hand once.
- A power cut during the trial also counts as a failed trial. The person can try the same version again.
- Whoever can write on the stick can also change EvolOS on it. The signature protects the way to the PC, not the stick itself. Only Secure Boot could change that.
- One maintainer signs alone. Somebody who steals the key and its passphrase can publish a version for everybody. Two of three signatures follow with three maintainers.

## Open

- What happens when the key has to change. The spare key of ADR 0017 is not built.
- Going back to the version before by hand
