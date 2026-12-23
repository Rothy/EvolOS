# ADR 0012: Keep the way open for portable apps and 3D graphics

- **Status:** Proposed, NOT APPROVED
- **Date:** 2026-12-23

## Context

The proposals in [ADR 0009](0009-webassembly-runtime.md), [0010](0010-gpu-service-and-graphics-api.md) and [0011](0011-existing-software-without-guest-systems.md) come much later. Some choices made until then could block them. This ADR separates what has to be decided now from what can wait. It changes no code and no [work package](../plan.md#next-work-packages).

## Proposal

### Decide now

These cost little today and are expensive to change once others build on EvolOS.

| Decision | Why now |
|---|---|
| **The kernel interface is not stable yet**, and no document promises it | Several calls are still missing, see below |
| **Code enters a cell only when a program is started.** Executable memory for running cells is never added as a side effect of something else | An exception is quickly made and hardly ever taken back |
| **Contracts depend on neither a programming language nor a processor.** No addresses, and no sizes that differ between processors | The first ability creates the first contract. Whether WIT is the language is decided there, as [ADR 0006](0006-abilities-elements-views.md) says |
| **Large data moves through shared memory, messages stay small** | Services designed now would otherwise send pictures and files as messages |
| **No service assumes that it owns the GPU, or that there is one** | Otherwise the interfaces of the display and the model would have to be changed together |

### Decide when the plan gets there

Each of these is also needed without the proposals. Whoever works on it checks the linked needs before fixing a design.

| Topic | Needed anyway for | Also think of |
|---|---|---|
| Give back mappings and take back rights | Services that run for a long time | [Windows and textures](../architecture/graphics-api-proposal.md#dependencies), [growing memory](../architecture/wasm-runtime-proposal.md#dependencies), reserved address ranges |
| Wait for an interrupt | Drivers for network and storage | GPU, sound |
| IOMMU | Drivers by strangers | GPU. Required before the first driver for a real one |
| Limits on processor time, better timing | Abilities by strangers | Picture and sound without stutter |
| Handling faults, data for each thread | Better error reports | [Runtimes for existing software](../architecture/application-compatibility.md#dependencies) |
| Manifest for packages | Store | Needs with a version, such as a runtime or a feature of the GPU |
| Second processor architecture | Phase 7 | The same package on both |

### Not needed

POSIX in the kernel, an own graphics standard, an own WebAssembly runtime and a hypervisor.

## Consequences

- The current work continues unchanged.
- Approving this ADR approves none of the proposals. Each of them, and each milestone, is decided separately.
