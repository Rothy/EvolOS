# Proposal: GPU service and EvolOS Graphics API (EGA)

> **NOT APPROVED.** A long-term proposal. Nothing on this page exists in EvolOS, and nobody should build it yet. The decision is in [ADR 0010](../adr/0010-gpu-service-and-graphics-api.md).

## Goal

Games and other 3D applications run in cells and use the GPU without ever touching its driver. The local language model can use the same GPU.

3D applications need almost everything at once: graphics, sound, input, files, network and steady speed. A system that runs them well can run nearly everything else.

## Shape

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

| Part | Responsible for |
|---|---|
| **EGA** | The interface for apps: windows, textures, shaders, pipelines, synchronization. A working title and **not a new standard**. It can be a thin layer over an established API |
| **Graphics service** | Screens, windows, several displays, putting the picture together. Grows out of today's [`display`](../../services/display) |
| **GPU service** | Memory and computing time of the GPU, for graphics and AI alike |
| **GPU driver** | One GPU family. As small as possible |

Rules for sharing:

- **The screen comes first.** A long answer of the model must not make a game or the pointer stutter.
- **Memory has limits.** A model can fill the whole GPU memory, so it can move to the processor when a game needs the room.
- **No leftovers.** What one cell leaves in GPU memory is never readable for another, above all not a conversation.
- **Never required.** The model and the interface also work on the processor alone.

Two systems with a similar separation show that this works. In [Genode](https://www.genode.org/documentation/release-notes/17.08), the first part that shares an Intel GPU had about 4,200 lines, and each client got its own page tables. Most of the complexity stays in Mesa, on the side of the app. Fuchsia separates its [GPU drivers](https://fuchsia.dev/fuchsia-src/development/graphics/magma/concepts/design) in a similar way.

## Existing projects

| Project | Use | To consider |
|---|---|---|
| [Vulkan](https://www.vulkan.org/) | Lowest layer for apps and computing | Large, but several others build on it |
| [Mesa](https://docs.mesa3d.org/) | Vulkan and OpenGL for many GPUs | Expects a system similar to Unix. Its software renderer translates shaders while running, so it needs executable memory |
| [Zink](https://docs.mesa3d.org/drivers/zink.html) | OpenGL on top of Vulkan | Part of Mesa |
| [ANGLE](https://github.com/google/angle) | OpenGL ES on top of Vulkan and others | Large build |
| [wgpu](https://github.com/gfx-rs/wgpu) | WebGPU in Rust, on top of Vulkan and others | Needs one of them below. Whether it runs without an operating system is to be checked |
| [`wasi:webgpu`](https://github.com/WebAssembly/wasi-gfx) | GPU for WebAssembly programs | Early proposal. Does not cover showing pictures on a screen |
| [Genode's GPU driver](https://genode.org/documentation/release-notes/21.11) | Example for sharing an Intel GPU between cells | AGPL with an exception. Reading is fine, taking code needs a legal check |

Others have brought Mesa to small systems. [Redox](https://www.redox-os.org/news/this-month-260228/) runs Vulkan on the processor, and [Haiku](https://www.phoronix.com/news/NVIDIA-Haiku-0.0.1) has an early driver for NVIDIA.

**Recommendation:** Vulkan as the lowest layer and WebGPU as the interface for portable apps. OpenGL comes through Zink. EGA then only adds what these do not cover: windows, rights and sharing.

## Which GPU first

| Candidate | For it | Against it |
|---|---|---|
| [VirtIO GPU](https://www.qemu.org/docs/master/system/devices/virtio/virtio-gpu.html) in QEMU | Everyone can test it, also automatically | Only shows pictures by default. 3D needs support on the host, which QEMU for Windows often lacks. Says nothing about real hardware |
| Intel graphics of the 7th generation | [Public manuals](https://www.intel.com/content/www/us/en/docs/graphics-for-linux/developer-reference/1-0/kaby-lake.html), no firmware needed for a first version, common in used PCs. Our test PC probably has it | Brings little for the model, see below |
| Newer Intel or AMD graphics | Can help the model | More complex, needs firmware from the vendor |
| NVIDIA | Widespread for AI | Needs firmware from the vendor. Documentation has to be checked |

**A GPU does not always make the model faster.** Graphics built into the processor share its memory. In [one small measurement](https://github.com/jsapede/llama-intel-igpu-bench) with an Intel UHD 630, a model wrote 25 tokens per second on the processor and 9 with Vulkan on the GPU. So this GPU would be chosen for graphics and to learn from, not for AI.

## Dependencies

| Area | Needed | Today |
|---|---|---|
| Kernel | Give back shared memory, for example when a window changes its size | No unmap. Only ending the cell takes memory back |
| Kernel | Steady timing for picture and sound | Three fixed priorities, switched every 4 ms, no deadlines |
| Kernel | Executable memory for shaders translated on the processor | Not possible, see [how the code runs](wasm-runtime-proposal.md#how-the-code-runs) |
| Kernel and drivers | Waiting for an interrupt of a device | No call for it. Drivers ask regularly |
| Kernel and drivers | IOMMU, so that a GPU reaches only the memory it was given | Only [VT-d from Intel](../adr/0060-devices-reach-only-their-memory.md), tried only in QEMU. Elsewhere, a driver for such a device could reach all memory |
| Kernel and drivers | Large memory for devices, also in pieces and above 4 GB | One contiguous piece below 4 GB |
| IPC | Finished pictures without copying, and a signal when they are ready | The display already shares the memory of a window and reports when a picture is shown. One picture at a time |
| Drivers | A common interface for GPU drivers | Only a common one for input devices. The screen uses what the firmware has set up |

Sound is needed too, but it gets its own proposal.

## Risks

| Risk | Answer |
|---|---|
| Drivers are by far the largest part of the work | One GPU family, computing or drawing only, before the next one |
| Some GPUs cannot interrupt a long task | The model works in short steps. Measure in G5 |
| A mistake in the driver freezes the GPU or the PC | Restart of the GPU as its own test, driver in its own cell |
| Data of another cell stays in GPU memory | Clear memory before handing it out, with a test that tries to read it |
| Mesa needs a large part of a Unix system | First find out what it really calls, in G2 |
| Firmware from the vendor cannot be checked by us | Prefer GPUs that work without it, and name it openly otherwise |

## Milestones

Each one is a proof of concept with its own approval. If it fails, we stop and record why.

| | Proof | Done when |
|---|---|---|
| **G1** | Two cells pass on moving pictures through shared memory | Steady 60 pictures per second in QEMU, and changing the size a thousand times leaves no memory behind |
| **G2** | A 3D scene drawn by the processor in a cell | It appears in a window, and the list of what Mesa needs from EvolOS is complete |
| **G3** | VirtIO GPU driver | The pictures from G2 reach the screen through the GPU service, and the GPU draws them itself where the host supports 3D. A crash of the driver does not stop the PC |
| **G4** | One computing task on a real GPU | The result matches the processor, the speed is measured, and another cell cannot read leftovers |
| **G5** | A 3D scene and the model at the same time | The scene stays steady while the model answers |
| **G6** | A WebAssembly program with 3D graphics | The same package runs on two different GPUs. Needs W4 |
