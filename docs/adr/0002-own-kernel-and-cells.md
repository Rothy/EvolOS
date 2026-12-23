# ADR 0002: Own kernel, and every part in a cell

- **Status:** Accepted, provisional
- **Date:** 2026-12-23
- **Replaces:** [ADR 0001](0001-uefi-firmware-for-v0.1.md)

## Context

Isolation is the core promise of EvolOS. As long as the firmware runs the PC, everything shares one memory and nothing can be isolated. Adding cells later below an existing chat would mean writing the chat twice.

## Decision

1. EvolOS leaves the firmware and runs its own microkernel. The kernel separates cells, passes messages and checks rights. It contains no drivers.
2. **Everything else is a cell from the first day**, also drivers, the window and the language model.
3. Rights are handles, as in seL4 and Zircon. There is no user, no root and no global namespace.
4. **Cells are native programs for now.** The plan names WebAssembly as the default. It makes sense as soon as strangers write abilities. For six cells of our own it would add a large runtime and slow down the model, and page tables isolate them already.
5. **One messaging model instead of POSIX.** Sending never blocks, and waiting works on several things at once. There are no signals, no fork and no files in the kernel.
6. The part of the kernel that decides about rights and memory does not touch hardware. It runs in ordinary tests, including one that makes random calls and checks all rules after each.
7. Kernel calls use a software interrupt instead of the faster `syscall` instruction, because it has fewer traps for a small team. Channels carry few messages, so speed does not matter yet.

## Consequences

- We need our own drivers. There are drivers for PS/2, USB input and the screen that the firmware has set up.
- A crash of a driver, the chat or the model does not stop the PC.
- The kernel is new and has had no independent security audit. seL4 remains the alternative if it does not hold up.
- The known gaps are listed in [How EvolOS works today](../architecture.md#known-limits).
