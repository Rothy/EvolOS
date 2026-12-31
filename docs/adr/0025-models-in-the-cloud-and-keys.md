# ADR 0025: Models in the cloud answer with the key of the user, kept in a KeePassXC file

- **Status:** Accepted
- **Date:** 2026-12-26

## Context

The included model answers everyday questions, but larger ones build much better [views](0020-views-by-the-model.md). Not everybody has a [strong computer at home](0014-stronger-models-in-the-home-network.md). [The plan](../plan.md#44-ai-runtime-and-orchestrator) allows models in the cloud, if the user agrees to it and always sees it.

Such a model needs a key that costs money when somebody steals it. [ADR 0015](0015-save-on-the-stick.md) forbids keys on the stick before there is a safe place for them, and everybody who finds the stick can read it. [ADR 0017](0017-drivers-from-the-internet.md) wants a new decision about our encryption before keys go through it.

## Decision

**Two providers to begin with: Mistral and Microsoft Foundry.** Both speak the same format as Ollama, so the picker talks to them in one way. Only Claude in Foundry has another one, the Messages format of Anthropic, which the picker speaks as well. Mistral is always at `api.mistral.ai`. Each customer of Foundry has an own address, and EvolOS accepts only the endings that belong to Microsoft.

**The keys are in a file of KeePassXC,** a free password manager for Windows, macOS and Linux. The user makes the database `keys.kdbx` there and puts it into the folder `EVOLOS` of the stick. The format KDBX 4 is open, encrypts everything with a passphrase and makes guessing slow with Argon2. We invent no format and no encryption, and the user has the same file as a backup. The password of an entry is the key, its address names the provider, and its user name names the models.

**A Foundry project names its models itself.** If the address of an entry is a whole project, `keys` asks this project for its deployments and offers those that can chat. So the user looks after them in one place. The fetcher can ask for this list and for nothing else there. `keys` reads the first page of it, and up to 32 models fit into Setup.

**Claude in Foundry counts as a provider of its own,** because Anthropic runs it and gets the chat, while Microsoft only sends the bill. So the user agrees to it separately, and the chat names Anthropic.

**EvolOS changes one thing in the file: the passwords of Wi-Fi networks,** which a person typed, for this PC or for devices. The maintainer decided this on 2026-12-29, see [ADR 0070](0070-keys-at-the-start.md). Before, EvolOS only read the file. It copies the locked file in two cases, each after a clear yes: to a disk during [the installation](0047-install-on-a-disk.md), and later from a plugged-in stick to the disk that EvolOS runs from. The user enters the passphrase once after each start.

**A cell of its own holds the keys.** `keys` gets random numbers and the date, and reaches no device. It opens the file, and nobody can ask it for a key of a model. The picker gives it a question for a model, and `keys` passes it on to the fetcher together with the key. So the chat, the picker, the model and the log never see one. The chat sees the passphrase while the user types it, and does not keep it.

**Only passwords of Wi-Fi networks leave `keys`,** to the two cells that need them. `wifi` gets those that this PC joins. Device management gets one at a time, and only if a person let devices have this network since EvolOS started, see [ADR 0070](0070-keys-at-the-start.md#wi-fi-for-devices). The chat gets the names of the networks and no password.

**The fetcher sends to fixed places,** as for [sharing](0024-sharing.md). Whoever asks names a provider and not an address. A key leaves this PC only after the server has proved with its certificate who it is.

**The model on this PC stays the default.** The user chooses a model in the cloud in Setup and agrees once for each provider. From then on, the chat says below the text field where the words go, also if a model in the cloud only takes over for one at home, and each answer says who gave it. If the provider does not answer, the next model of the list takes over, and at last the one on this PC. The other direction needs the user: a chat that began on this PC goes to the cloud only if the user chose such a model.

**The encryption stays with rustls and RustCrypto.** Nothing else fits all our conditions: ring and AWS-LC need a C compiler, and Graviola needs newer processors. Our tests reach both providers with it, refuse a false one, and no crate in our build has a known vulnerability. We look again when one of the others changes, or when somebody audits EvolOS.

## Alternatives

- **An own format for keys.** Less code to read a file, but nobody else could check, open or repair it, and a mistake in it would cost real money.
- **Type the key into EvolOS.** Such a key has more than 30 letters without any meaning, and a safe way to write it down is needed anyway.
- **A key vault in the cloud.** It needs an account, and a key to open it.
- **A hardware key.** Safer, but not everybody can buy one. It can come later as a second lock.
- **The Agent Framework of Microsoft** for Foundry. It is made for .NET and Python. We use one kind of request, and that is plain HTTP.

## Consequences

- What the user writes can leave the home. The [handbook](../../sdk/handbook/topics/privacy.md) says when.
- Whoever takes over the driver of a device can still reach all memory, also an open key, on a PC without an [IOMMU that EvolOS uses](../architecture.md#known-limits). A key with a spending limit at the provider keeps the damage small.
- The strength of the file is the strength of its passphrase. Somebody with the stick can try passphrases on another computer as long as they like.
- Files from KeePassXC with a key file or a YubiKey cannot be opened, nor the older format KDBX 3.
- Microsoft documents the list of deployments only for signing in with Entra ID. A real project also answers to its key, tried in QEMU with the real service on 2026-12-28. If a project refuses, the address of the resource with the names of the deployments in the user name still works.
- With a key, Foundry gives models but no agents and tools. They need Entra ID.
- An organization that allows only signing in with Microsoft Entra ID cannot use its Foundry with EvolOS yet.
- `keys.kdbx` can be copied to another EvolOS as it is, because it is encrypted. It is a base for sharing secrets between devices and people. How that works is not decided yet.
