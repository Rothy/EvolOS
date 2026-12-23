# ADR 0009: Portable apps and 3D graphics

- **Status:** Proposed, a long-term idea. Not approved for implementation
- **Date:** 2026-12-23

## Context

Games and other 3D applications need almost everything an operating system offers at once: graphics, sound, input, files, network and steady speed. A system that runs them well can run nearly everything else. They are also the case where [apps remain](../plan.md#47-abilities-and-views-instead-of-apps).

EvolOS should run software independently of the operating system and the processor it was made for, without Linux or Windows as host or guest.

## Proposal

Two parts, both outside the kernel and in cells of their own.

### 1. A WebAssembly runtime

The plan already names [WebAssembly as the default](../plan.md#42-cell-model) for abilities and apps. The goal here is one package that runs unchanged on x86-64, ARM64 and RISC-V.

- A program reaches files, network, graphics and other cells only through stable interfaces and the rights it was given. [WASI](https://wasi.dev/) is used where it fits.
- The runtime limits memory and processor time, and starts and stops programs.
- MCP servers can run in it too.

We evaluate existing runtimes instead of writing one. Each needs a port to EvolOS:

| Runtime | For it | Against it |
|---|---|---|
| [Wasmtime](https://docs.wasmtime.dev/stability-platform-support.html) | Rust, runs without an operating system, supports the component model | Without an operating system, programs must be compiled beforehand on another system |
| [WAMR](https://github.com/bytecodealliance/wasm-micro-runtime) | Small, made for porting, with interpreter, compilation beforehand and JIT | Support for the component model is to be checked |
| [Wasm3](https://github.com/wasm3/wasm3) | Small interpreter | Only minimal maintenance |

**Compilation needs a decision about the kernel.** A cell cannot create executable code today, which is a strong protection. An interpreter works within this rule. JIT, and code compiled beforehand that is loaded later, need a new and narrow right or a separate cell that starts the result as a program.

### 2. The GPU as a service, for graphics and AI

The local language model should be able to use the GPU too. So the GPU is shared from the start and does not belong to the graphics.

```text
app                                      model
 |                                         |
established graphics API,                  |
or a layer that translates it              |
 |                                         |
EvolOS Graphics API (EGA)                  |
 |                                         |
graphics service                           |
 |                                         |
 +------------- GPU service ---------------+
                    |
                GPU driver
                    |
                 hardware
```

- The GPU service shares out memory and computing time. The screen comes first, so a long answer of the model must not make a game or the pointer stutter.
- A model can fill the whole GPU memory. The service sets limits, and the model can move to the processor when a game needs the room.
- What one cell leaves in GPU memory must never be readable for another, above all not a conversation.
- The model still runs on the processor alone. The GPU makes it faster and is never required.
- Neither apps nor the model reach the GPU driver. Both services and the driver are cells of their own.
- The graphics service is responsible for screens, windows, textures, shaders, synchronization and several displays.
- **EGA is a working title for an internal interface, not a new standard.** It can be a thin layer over an established API. We design our own only if the existing ones prove insufficient.

| To evaluate | Candidates |
|---|---|
| API for apps | Vulkan, WebGPU, OpenGL, OpenGL ES |
| Reuse or port | [Mesa](https://docs.mesa3d.org/), [Zink](https://docs.mesa3d.org/drivers/zink.html) (OpenGL on Vulkan), [ANGLE](https://github.com/google/angle) (OpenGL ES on others), [wgpu](https://github.com/gfx-rs/wgpu) (WebGPU in Rust) |
| Computing for AI | Compute shaders of Vulkan or WebGPU, which work on GPUs of several vendors. The interfaces of a single vendor are faster in some cases, but tie us to it |
| WebAssembly | [`wasi:webgpu`](https://github.com/WebAssembly/wasi-gfx), an early proposal for access to the GPU |

Because OpenGL can run on top of Vulkan, one modern API at the bottom may be enough.

### Existing software

Later, further runtimes could run software that was not made for EvolOS: a Java runtime, and layers for programs made for Linux or Windows. A full hypervisor is not a priority. The [mini VMs](../plan.md#42-cell-model) in the plan are for isolation and stay possible.

### Stores

A package can name what it needs, such as a runtime, a graphics layer, sound or features of the GPU. The package manager finds these in the [stores the user trusts](../plan.md#5-federated-store-ecosystem). What is missing can become a proposal for the [builder](../plan.md#6-ai-assisted-builder-find-create-test-share), with the same checks as everything else.

## Questions to answer before a decision

1. Which runtime can be ported with the least effort, and how fast is it compared to a native cell?
2. How may a cell get executable code without weakening the isolation?
3. Which API is the lowest layer, and does it serve graphics and AI, for both WebAssembly and native programs?
4. How do large textures and finished pictures move between cells quickly enough? Messages alone will not do, so this needs shared memory.
5. How well can a GPU be shared? Some cannot interrupt a long computation, so the model may have to work in short steps.
6. How much faster does the model get on common GPUs, also on those built into the processor, which share its memory?
7. Which GPU comes first? The driver is probably the largest part of the work, and it needs [public documentation](../plan.md#6-ai-assisted-builder-find-create-test-share) and the IOMMU.
8. Can Mesa draw on the processor first, so that everything above the driver can be built and tested without one?

## Consequences

- Nothing changes in the [next work packages](../plan.md#next-work-packages). The runtime comes with the first abilities by strangers, and GPU drivers come much later.
- Shared memory, sound and precise timing are needed for games anyway. When we work on them for other reasons, we keep games in mind.
- The model may be the first user of a GPU driver, because computing needs neither windows nor a graphics API for apps. Games then build on a driver that has already been tested.
- The engine of the model works only on the processor today and needs a second path for the GPU.
