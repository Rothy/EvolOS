# ADR 0021: A list of language models in the repository

- **Status:** Accepted
- **Date:** 2026-12-24

## Context

The stick brings one small language model, so that EvolOS works without a network. Many PCs could run a better one. Somebody has to know which models exist, what they need and where they are, and this changes every few months.

## Decision

- **[`services/library/models.json`](../../services/library/models.json) is the one place for it.** For each model it names the size, the memory it needs, the license, the source, the exact version and the checksum. Changing it is a pull request like any other.
- **EvolOS brings a copy and fetches the newer one from GitHub.** Without a network the copy is enough.
- **The model on the stick is the default.** Setup recommends a larger one only if the memory of this PC is enough for it, and everybody may choose any other. What does not fit is shown with the reason and cannot be chosen.
- **Nothing is loaded without a click.** The question names the size and the source.
- **The checksum decides, not the server.** The list comes over an encrypted connection from our repository and names the checksum of each file. So it does not matter which server hands out a file, and a changed file is refused. EvolOS still only connects to servers it knows. Hugging Face sends each download on to a server near the user, so every name below `cdn.hf.co` counts as known, and the log names a server that was refused.
- **EvolOS reads GGUF,** the format in which almost all of these models are published. So nobody has to convert a model and upload it again.
- **A cell of its own, `library`, holds no rights.** It reads the list, compares checksums and hands the bytes to the storage, which only writes.
- **EvolOS makes new files on the stick by itself,** unlike in [ADR 0015](0015-save-on-the-stick.md). The size of a model is not known when the firmware is still there. It does so only on the stick from which it started, and in an order that keeps all other files whole when the power fails.
- **Another model takes over without a restart of the PC.** Only the cell with the model starts again, now with the other file, and reads it from the stick. The chat, open views and all other cells go on, and the new model gets the conversation so far. The boot loader reads only the model of the start. As soon as another one is chosen, the memory of the first is free again, so there is never room needed for both.
- **The cell with the model can ask the storage for one file only,** the one that the manager wants to run. It names no file, it cannot write, and it sees the bytes in memory that it can only read.
- **The model that came with the stick stays.** If the chosen one is missing, does not fit into memory or its file is damaged, the included one takes over at once, and EvolOS Setup says why. The choice and the file stay, so EvolOS tries the chosen one again at the next start. The manager decides this, and only from the chosen one to the included one, so it cannot go around in circles. A model that crashes later simply starts again.

## Consequences

- Until the list is signed as in [ADR 0017](0017-drivers-from-the-internet.md), whoever controls our repository controls the list. The model holds no rights, which limits the damage.
- The list only names models that somebody has started in EvolOS.
- A file on the stick can have at most 4 GB, because of its file system. Larger models have to wait until EvolOS runs from a disk.
