# ADR 0070: EvolOS asks for the passphrase of the keys at the start, and saves Wi-Fi passwords with them

- **Status:** Accepted, decided by the maintainer
- **Date:** 2026-12-29

## Context

The keys for models in the cloud and the passwords of Wi-Fi networks are in one [encrypted file](0025-models-in-the-cloud-and-keys.md). Until now, a person had to know that Setup has a place to open it, and had to go there after each start. Before that, neither the cloud nor Wi-Fi worked.

The maintainer decided on 2026-12-29: "beim Rechnerstart fragen wir statt User jetzt erstmal nach dem Keys Passwort, bevor der Home Screen oder weiteres kommt." In English: when the PC starts, we first ask for the password of the keys, instead of for a user, before the home screen or anything else comes.

In the same message: "WLAN Passwort auch die die Keys speichern." In English: save the Wi-Fi password in the keys as well. Until then, EvolOS only read this file, and whoever typed a Wi-Fi password in Setup typed it again after each start.

## Decision

**If there is a file of keys, its passphrase is the first question.** It fills the screen before the chat, a view or the setup of the first start. The right passphrase opens the keys, and everything goes on by itself. A wrong one says so, and the person tries again as often as they like. Without a file, the start is as before.

**There is always a second way: "Continue without your keys".** A forgotten passphrase must not take a PC away from somebody. The keys can still be opened later in Setup.

**This is no lock for the PC, and EvolOS does not say so.** The passphrase protects the file of keys and nothing else. Whoever sits in front of the PC can continue without it and then sees the settings, the views and what is on the disks. A real lock would need users and an encrypted disk, and that is another decision.

**Nothing waits for the answer.** The question is only a view of the chat. Drivers, the network, updates and the [check of a new version](0049-updates.md) go on behind it, so nobody has to type anything within 30 seconds. After a crash of the chat, the question does not come back. A newer chat takes over only after the answer.

**The question waits at most 8 seconds for the file.** On a PC with a slow stick, the chat comes first. If the keys are found later and nobody has used the chat yet, the question still comes.

**The layout of the keyboard is on the same screen,** because nobody sees which letters they type. A click changes it, and the choice is saved.

**A Wi-Fi password that works goes into the file of keys.** As soon as a network accepted a password that a person typed, `wifi` gives it to `keys`. The entry is the one that EvolOS reads: the address is `wifi:`, and the user name is the name of the network. If there is one already, only its password changes, and the entry before it goes into its history. An open file needs no question. For a locked one, Setup asks for the passphrase right there. Without a file, the person chooses a passphrase of at least 8 letters, and EvolOS makes one. Its letters are visible, because nobody could open the file after a typing error. Whoever does not answer uses the password until the PC is off, as before.

**Nothing in the file gets lost.** It can hold much that EvolOS does not know: attachments, own fields, the history, the bin, data of other programs. So `keys` changes the one entry in the text of the file and copies everything else as it is. If it does not understand something that it needs for this, it leaves the file alone and says so.

**Each change encrypts anew.** The seed, the start value and the key for the passwords inside are random each time. How slow guessing is stays as the person chose it, and so does the salt for it, so the passphrase is not needed again. While the keys are open, `keys` has the result of the slow step in its memory, and not the passphrase. A new file uses Argon2id with 64 MB and 10 rounds.

**The old file counts until the new one is proven.** `keys` opens what it made with the same key before it leaves the cell. `storage` writes it into free space, reads it back, and only then changes the entry in the folder. The file before stays as `keys-old.kdbx` until the next change. We tested a power cut after every single write: `keys.kdbx` is always the old file or the new one, and always whole. If another file is there than the one that was opened, for example from another PC, `storage` leaves it alone.

**`keys` gets two rights for this:** random numbers and the date, which each entry has. It still reaches no disk and no network.

## Alternatives

- **Users with passwords.** What the word "start" makes one expect. They protect nothing as long as the disk is readable for everybody, and they are one more password.
- **No second way.** It would look safer and be a lie, because the stick or the disk can be read in every other PC.
- **Ask only when something needs a key.** Fewer questions, but Wi-Fi needs it nearly at once, and then the question interrupts something.
- **Save the Wi-Fi password with the settings.** Everybody who finds the stick could read it. Only a restart from far away accepts this, [for one start](0073-operate-another-evolos.md#back-into-the-wi-fi).
- **Only remind the person to use KeePassXC.** That was the way until now. It needs a second PC, and nearly nobody does it for a Wi-Fi password.
- **Make a file only for Wi-Fi passwords.** It could not damage the keys for the cloud, but it is a second passphrase, or a second file that opens with the first one.

## Consequences

- A person with keys types one passphrase after each start and nothing more.
- A person who saves a Wi-Fi password in a new file has this question at each start from then on. Setup says so before.
- A password that somebody replaced is still in `keys-old.kdbx` and in the history of its entry, both encrypted.
- The file is not bigger than 128 KB. If there is no room for a password, Setup says so.
- EvolOS writes nothing else into the file. Keys for models still come from KeePassXC, which also opens a file that EvolOS made.
- The passphrase goes from the window through the chat to `keys`, as it does in Setup. The chat does not keep it.
