# Proposal: Existing software on EvolOS

> **NOT APPROVED.** A long-term proposal. Nothing on this page exists in EvolOS, and nobody should build it yet. The decision is in [ADR 0011](../adr/0011-existing-software-without-guest-systems.md).

## Goal

EvolOS can run software that was not made for it, without Linux or Windows as host or guest. Each kind of software gets its own runtime, and a runtime is a package like any other: optional, replaceable and without special rights.

## Runtimes

| Order | Runtime | For | State |
|---|---|---|---|
| 1 | **Native** | System services, drivers, the model | Exists |
| 2 | **WebAssembly** | Abilities, portable apps, MCP servers | [Proposal](wasm-runtime-proposal.md) |
| 3 | **Recompiled programs** | Open source software in C, C++ or Rust | Idea |
| 4 | **Java** | Programs for the Java virtual machine | Idea |
| 5 | **Linux programs** | Programs without available source code | Idea |
| 6 | **Windows programs** | The same for Windows | Idea, needs most of 5 |
| None | **Hypervisor** | Whole guest systems | Explicitly not a priority. The [mini VMs](../plan.md#42-cell-model) of the plan are for isolation and stay possible |

The order follows the effort and what a later step can reuse. An app says which runtime it needs, never the other way round.

## How others do it

| Way | Example | What it means for us |
|---|---|---|
| A C library translates to the system's own interface, and programs are recompiled | [relibc](https://www.redox-os.org/news/porting-strategy/) of Redox, in Rust | Best relation of effort and benefit. The library runs inside the cell and the kernel does not change |
| Java without code for a certain processor | [Zero](https://openjdk.org/projects/zero/) of OpenJDK, a [port for Haiku](https://openjdk.org/projects/haiku-port/) | Slow, but portable. Fast Java translates code while running |
| Linux calls are rebuilt outside the kernel | [Starnix](https://fuchsia.dev/fuchsia-src/contribute/governance/rfcs/0082_starnix) of Fuchsia, in Rust, without the Linux kernel | Closest to our cells. Fuchsia names speed, signals and files as the hard parts |
| Windows interfaces are rebuilt | [Wine](https://www.winehq.org/), with [ports for Haiku](https://github.com/RenkuOS/Wine) maintained outside of Wine | Expects a system similar to Unix below. LGPL |

**POSIX stays out of the kernel**, as decided in [ADR 0002](../adr/0002-own-kernel-and-cells.md). A runtime can offer files, signals and processes inside its cell and translates them into messages and handles.

**No promise for every program.** Such a layer is never complete, and software with copy or cheat protection inside the kernel of its system will not run.

## Rights

- A program gets no more rights because it is old. It sees only the files, the network and the screen it was given, even if it believes it sees a whole computer.
- Several programs share a runtime package, but never a runtime cell, unless they belong together.
- A runtime is foreign code. It is checked and updated like every package.

## Dependencies

In addition to those of [WebAssembly](wasm-runtime-proposal.md#dependencies) and [graphics](graphics-api-proposal.md#dependencies):

| Area | Needed | Today | For |
|---|---|---|---|
| Kernel | A register that points to the data of the current thread | No call sets it, and it is not saved for each thread | 3 to 6 |
| Kernel | Reserve, protect and release memory in small parts | Not possible | 4 to 6 |
| Kernel | Catch faults and calls of a program from another cell | A fault ends the cell, a foreign call is not passed on | 5 and 6 |
| Kernel | More than 32 threads for each cell | Fixed limit | 4 to 6 |
| IPC | Data service with files and folders for each cell | Only [settings](../adr/0015-save-on-the-stick.md) are saved | 3 to 6 |
| Drivers | Disks inside the PC, sound, network for all cells | USB input and disks, screen, network cards of Intel and of virtual machines | 3 to 6 |

## Packages and stores

- A package names what it needs in its [manifest](../plan.md#53-example-manifest-illustrative-not-a-binding-schema-yet): a runtime, a graphics interface, sound or features of the GPU, each with a version.
- The package manager looks for it in the [stores the user trusts](../plan.md#5-federated-store-ecosystem) and shows what would be added.
- What is missing can become a proposal for the [builder](../plan.md#6-ai-assisted-builder-find-create-test-share). Generated code goes through the same checks and is never trusted automatically.

## Risks

| Risk | Answer |
|---|---|
| The layers grow without end and take all the work | Each layer needs its own group of maintainers before it starts |
| Old interfaces shape the kernel | A layer adapts to the kernel. Every new call must also serve something else |
| Nobody writes for EvolOS, because old programs run | Abilities and views stay the main way, apps the exception |
| Licenses or trademarks | Check before each port. Names of others only to describe compatibility |

## Milestones

Each one is a proof of concept with its own approval. If it fails, we stop and record why.

| | Proof | Done when |
|---|---|---|
| **C1** | An open source program in C, recompiled with a small C library | It passes its own tests in a cell, without a change in the kernel other than those approved before |
| **C2** | A simple Java program | It runs with an interpreter, and the list of missing parts is complete |
| **C3** | An unmodified Linux program for the command line | It runs without the source code and is refused what the user did not grant |
| **C4** | A Windows program with a window | Only planned after C3 and G3 |
