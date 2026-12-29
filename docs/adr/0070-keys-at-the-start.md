# ADR 0070: EvolOS asks for the passphrase of the keys at the start

- **Status:** Accepted, decided by the maintainer
- **Date:** 2026-12-29

## Context

The keys for models in the cloud and the passwords of Wi-Fi networks are in one [encrypted file](0025-models-in-the-cloud-and-keys.md). Until now, a person had to know that Setup has a place to open it, and had to go there after each start. Before that, neither the cloud nor Wi-Fi worked.

The maintainer decided on 2026-12-29: "beim Rechnerstart fragen wir statt User jetzt erstmal nach dem Keys Passwort, bevor der Home Screen oder weiteres kommt." In English: when the PC starts, we first ask for the password of the keys, instead of for a user, before the home screen or anything else comes.

## Decision

**If there is a file of keys, its passphrase is the first question.** It fills the screen before the chat, a view or the setup of the first start. The right passphrase opens the keys, and everything goes on by itself. A wrong one says so, and the person tries again as often as they like. Without a file, the start is as before.

**There is always a second way: "Continue without your keys".** A forgotten passphrase must not take a PC away from somebody. The keys can still be opened later in Setup.

**This is no lock for the PC, and EvolOS does not say so.** The passphrase protects the file of keys and nothing else. Whoever sits in front of the PC can continue without it and then sees the settings, the views and what is on the disks. A real lock would need users and an encrypted disk, and that is another decision.

**Nothing waits for the answer.** The question is only a view of the chat. Drivers, the network, updates and the [check of a new version](0049-updates.md) go on behind it, so nobody has to type anything within 30 seconds. After a crash of the chat, the question does not come back. A newer chat takes over only after the answer.

**The question waits at most 8 seconds for the file.** On a PC with a slow stick, the chat comes first. If the keys are found later and nobody has used the chat yet, the question still comes.

**The layout of the keyboard is on the same screen,** because nobody sees which letters they type. A click changes it, and the choice is saved.

## Alternatives

- **Users with passwords.** What the word "start" makes one expect. They protect nothing as long as the disk is readable for everybody, and they are one more password.
- **No second way.** It would look safer and be a lie, because the stick or the disk can be read in every other PC.
- **Ask only when something needs a key.** Fewer questions, but Wi-Fi needs it nearly at once, and then the question interrupts something.

## Consequences

- A person with keys types one passphrase after each start and nothing more.
- The passphrase goes from the window through the chat to `keys`, as it does in Setup. The chat does not keep it.
