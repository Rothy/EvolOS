# Proposal: WebAssembly runtime

> **NOT APPROVED.** A long-term proposal. Nothing on this page exists in EvolOS, and nobody should build it yet. The decision is in [ADR 0009](../adr/0009-webassembly-runtime.md).

## Goal

One package runs unchanged on every processor EvolOS supports, in any language that compiles to WebAssembly, and reaches only what the user granted. The [plan](../plan.md#42-cell-model) already names WebAssembly as the default for abilities and apps. This page describes how to get there.

## Shape

```text
package  ->  runtime cell  ->  channels  ->  services
             one for each       only those
             program            it was given
```

- **Each program gets its own runtime cell.** A flaw in the runtime then exposes one program and not all of them. The kernel stays the boundary, and the checks of WebAssembly are a second one.
- **An import is a handle.** A program can only call what its cell holds a handle for. Files, network and MCP servers are reached through services and never directly.
- **Contracts instead of system calls.** Programs see interfaces described in [WIT](https://component-model.bytecodealliance.org/design/wit.html), if the first ability confirms it. [WASI](https://wasi.dev/) is used where it fits our rights.
- **The manager starts, limits and ends** these cells like all others. MCP servers are programs like any other.

## Existing runtimes

None of them runs on EvolOS without a port.

| | [Wasmtime](https://docs.wasmtime.dev/stability-platform-support.html) | [WAMR](https://github.com/bytecodealliance/wasm-micro-runtime) | [Wasm3](https://github.com/wasm3/wasm3) |
|---|---|---|---|
| Language | Rust | C | C |
| License | Apache-2.0 with LLVM exception | Apache-2.0 with LLVM exception | MIT |
| Interpreter | Pulley, needs programs translated beforehand | Yes | Yes |
| Translated beforehand | Yes | Yes | No |
| Translated while running | Only on a full operating system | Yes | No |
| Component model | Yes, also without an operating system | [Requested since 2023](https://github.com/wasm-micro-runtime/wasm-micro-runtime/issues/2126), state to be confirmed | No |
| Port | Implement a small C interface that is not guaranteed stable | [Porting guide](https://github.com/bytecodealliance/wasm-micro-runtime/blob/main/doc/port_wamr.md) | Little code |
| Maintenance | Active | Active | Minimal, according to its README |

**Recommendation:** Try Wasmtime with Pulley first. It is written in Rust, supports the component model and should need no executable memory. WAMR is the comparison. Wasm3 is out, because nobody would fix its flaws in time.

## How the code runs

| Way | Kernel change | Speed | Assessment |
|---|---|---|---|
| Interpreter | None expected | Slowest | First step, enough for most abilities |
| Translated beforehand by a separate cell and started as a program | Perhaps none | Fast | Goal for 3D applications |
| Translated while running (JIT) | New right to create executable memory | Fast | Avoid as long as possible |

The second way fits EvolOS well. Code enters a cell only when the manager starts a program. A translator without any other rights could turn WebAssembly into such a program, and the page tables limit it like every other cell. A flaw in the translator would then harm only the program it produced. This is our own idea. No runtime named above produces EvolOS programs today, so milestone W4 has to prove it.

## Dependencies

| Area | Needed | Today |
|---|---|---|
| Kernel | Executable code | Only through `CellSpawn`, up to 16 MiB as a file and 64 MiB in memory. Mapped memory is never executable |
| Kernel | Memory that grows and is given back | No unmap. A cell can map 256 pieces in its whole life |
| Kernel | A large reserved address range, so that most bounds checks can be left out | Not possible. The runtime has to check each access, which is slower |
| Kernel | Handling a fault of the program | A fault ends the cell. This is fine with one program for each cell |
| Kernel | A limit on processor time | Only memory is limited. Three priorities share the processor |
| IPC | Contracts that do not depend on Rust or on one processor | Messages are Rust enums of up to 1024 bytes |
| IPC | Large data | Works today: memory is shared by passing on a handle |
| Drivers | None directly | Programs only talk to services |

## Risks

| Risk | Answer |
|---|---|
| The port has to follow an interface that changes | Keep the port in one folder, fix the version, test each update |
| A flaw in the runtime breaks out of WebAssembly | It is still inside a cell without other rights |
| Many cells need too much memory, because each holds a runtime | Measure in W2, then share the read-only parts |
| Interpreted programs are too slow | W4 before anything that needs speed is promised |
| WASI expects files and sockets, which EvolOS does not have in this form | Offer only the parts that fit, and say which |

## Milestones

Each one is a proof of concept with its own approval. If it fails, we stop and record why.

| | Proof | Done when |
|---|---|---|
| **W1** | Wasmtime and WAMR as an experiment on the development PC, without an operating system layer | Size, memory and speed of both are compared with native code, and one is chosen |
| **W2** | One fixed program in an EvolOS cell, without any rights | It runs in QEMU, and the memory for each cell is known |
| **W3** | One ability with a contract | It works with its right and is refused without it. An endless loop and a memory leak are stopped |
| **W4** | A program translated beforehand by a separate cell | It passes the same tests as in W3, without executable memory for running cells |
| **W5** | The same package on a second processor architecture | The identical file passes the same tests on both |
| **W6** | An MCP server as a package | Allowed calls work, forbidden ones are refused and visible to the user |
