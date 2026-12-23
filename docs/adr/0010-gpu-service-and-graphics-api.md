# ADR 0010: The GPU is a service for graphics and AI

- **Status:** Proposed, NOT APPROVED
- **Date:** 2026-12-23

## Context

Games and other 3D applications need a GPU, and the local model could use one too. If the GPU belonged to the graphics, the model would have to be added later against that design.

## Proposal

1. A GPU service shares out memory and computing time. Graphics service, model and driver are cells of their own.
2. The screen has priority, memory has limits, and leftovers are never readable for others. Everything also works without a GPU.
3. Vulkan is the lowest layer, WebGPU the interface for portable apps, and OpenGL runs on top of Vulkan. EvolOS Graphics API (EGA) only adds windows, rights and sharing. It is not a new standard.
4. The first driver is for the VirtIO GPU, so that everyone can test it.

Comparison, dependencies, risks and milestones are in the [proposal](../architecture/graphics-api-proposal.md).

## Consequences

- Much of the path above the driver can be built and tested without real hardware.
- A GPU built into an older processor may not make the model faster. The first real GPU is therefore chosen by a measurement and not by a guess.
- The engine of the model needs a second path for the GPU.
