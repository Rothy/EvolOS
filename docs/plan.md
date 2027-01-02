# EvolOS: the full plan

> **Status:** Early prototype. What works and which hardware was tested is listed in the [README](../README.md#what-works-today), how it works in [How EvolOS works today](architecture.md). This document is vision and architecture draft.
>
> **Short version:** [README.md](../README.md) · **License:** [overview](../LICENSING.md)
>
> **Try it:** [USB stick guide](usb-stick.md)
>
> **Working title:** EvolOS (provisional). This document is the initial, authoritative product and development description for coding agents and contributors. It describes goals and proposed solutions. Assumptions must not be treated as features that already exist.

## What EvolOS should feel like

**Plug in, try, install, chat.** (Target picture, not implemented yet.)

1. The PC boots from the USB stick. EvolOS first runs directly from the stick without changing the disk and shows which hardware works.
2. Only after the user explicitly confirms the displayed disk is it erased completely and EvolOS installed. A fixed installer does this, not the LLM.
3. After startup, the chat appears immediately. The model runs locally, in the home network or in the cloud, depending on the device and the user's choice.
4. In the background, EvolOS checks the network, store and primary storage. It suggests missing drivers or abilities but does not install them unasked.
5. Instead of looking for apps, users say what they need: "I want to write a letter", later "I need footnotes". EvolOS assembles the right view from existing abilities and extends it, just for now or permanently.

## 1. Mission

EvolOS is an **independent, AI-centric, bootable operating system** that is not built on a Linux, BSD, Windows or macOS kernel. It should work on as much hardware as possible, from microcontrollers, phones and PCs that no longer get a current Windows or macOS to powerful workstations, provide basic AI functions locally and offline, and integrate local or remote LLMs, MCP tools and software components when needed.

**The intention is to question computers as we have used them so far, and to find better solutions where they exist.** Generic operating systems start generic apps, and both carry decades of legacy. With AI, a computer can instead do exactly what its user needs. E-mail is an example: a mail is usually either an asynchronous chat or a task, so EvolOS should show it as a chat or a task instead of in a mail program. Every familiar concept has to pass this test before EvolOS adopts it.

The system should be small, modular, transparent, secure and extensible by its community. Instead of recreating a classic desktop OS with a chatbot, EvolOS treats AI orchestration, abilities, permissions and dynamically available tools as central concepts.

Classic systems usually run programs with the rights of the logged-in user. That is too much trust, above all for AI agents. In EvolOS, every task therefore runs in its own **cell**, no matter whether a person, a program or an AI started it. A cell starts without rights and gets only what it currently needs. Data belongs to the user and not to the device.

**Guiding idea:** What the base system does not include, it can find through trusted stores. If a component is missing, an AI-assisted builder can support its development. Generated code is **never considered trustworthy merely because an AI wrote it or because it compiled successfully**.

## 2. Non-negotiable product principles

1. **Own OS with a minimal, replaceable kernel:** Own kernel, own system services and own APIs; no renamed Linux or other existing operating system as the runtime base. The kernel only isolates and enforces rights. Everything else sits above it and uses it exclusively through a narrow, versioned interface. Development tools may run on Linux, macOS or Windows; the target system stays independent.
2. **Free for end users, permanently:** No usage fee, no mandatory account, no artificially locked features. Local use should be possible without central services.
3. **Open and federated:** A public default store is only an entry point. Any number of additional public, decentralized, private and local stores must be possible. No exclusive gatekeeper. The same holds for our websites and services: we run a main one, and anybody can run their own, also only inside their network.
4. **Offline first:** Installed applications, drivers, MCPs and local models work without internet access, as long as the function itself needs no external resource. Primary storage in the user's own network (such as a NAS) is reachable without internet access. Without a connection to primary storage, cached data remains usable.
5. **Replaceable AI:** No obligation to use a particular model, model provider or cloud service. Models on the device, in the home network and in the cloud are interchangeable backends. A switch to the cloud never happens without approval.
6. **Least privilege:** All applications, MCPs and drivers receive explicitly limited capabilities. LLMs get no uncontrolled shell or hardware access.
7. **Community ownership as a long-term governance goal:** Open development, transparent decisions and traceable finances. The exact legal form and any transfer of rights are still to be decided.
8. **Commercial value funds the community:** Revenue from optional marketplace, cloud, support, certification and partner services should flow back into the community. **A general mandatory fee on every commercial use would be incompatible with OSI-compliant open source and must not be implemented as a license obligation.**
9. **Verifiability:** Reproducible builds, signed artifacts, independent tests, documented trust boundaries and, later, formal verification of security-critical components.
10. **Portability:** An architecture-independent core with clearly separated platform and driver layers.
11. **Cells instead of programs with user rights:** AI sessions, loops, abilities, servers, apps and services each run in their own isolated cells. A cell starts without rights, receives them individually and, where possible, for a limited time, and can pass on at most the rights it holds itself.
12. **Data belongs to the user, not the device:** User data is reachable from all of the user's devices. A device holds only an encrypted cache and is replaceable. The user decides where primary storage is located (NAS, own server, cloud or one of their own devices).
13. **Abilities instead of apps:** EvolOS consists of shared abilities (such as reading or editing a PDF) that appear where the user needs them. Each ability has a common standard and a visible default solution; the implementation behind it remains replaceable. The local system determines the interface. Apps remain possible for cases such as games, as long as they are needed. Improving things together is the easiest path, but not an obligation.

## 3. Target platforms

| Platform | Goal | Priority / limitations |
|---|---|---|
| x86-64 UEFI in QEMU | First reference platform | P0 |
| Older PCs without support for a current Windows | Bring them back to life, mainly with a model in the home network or a small local one | P1 |
| Older Intel Macs, e.g. Mac mini 2012 | First possible physical test devices | P1; test EFI, USB, Ethernet, graphics and power management separately |
| Other Intel Macs without T2 | Broader support for old devices | P2; drivers depend on the model |
| Powerful workstations | Central AI node for the other devices, or a place for other heavy computing | P2; needs the network, then GPU drivers |
| ARM64/AArch64, documented board | Second architecture | P2; own boot/HAL port |
| Raspberry Pi | ARM test platform, mainly with a remote model | P2; depends on board and firmware; Ethernet before Wi-Fi |
| RISC-V | Long-term architecture port | P3 |
| Tablets with an Intel or AMD processor | First tablets, [used by touch](https://github.com/Rothy/EvolOS/issues/35) | P2; probably without a port, but touch and Wi-Fi may need drivers |
| Android smartphones and tablets | Research goal for selected unlockable devices | P3; bootloader, proprietary firmware, modem, camera, GPU, power management |
| iPad, 6th generation (2018) | Research goal, because others have shown that another system can start on it | P3; needs ARM64, and a computer with a cable for each cold start |
| iPhone, other iPads and Apple silicon Macs | Long-term research, no early commitment | Strong boot and hardware restrictions |
| ESP32 and other microcontrollers | EvolOS Embedded instead of full EvolOS, e.g. for sensors, switches, a display or a microphone | [Own small firmware](adr/0029-evolos-embedded.md) that pairs with an EvolOS device; no local LLM and no equivalent cell isolation |
| PowerPC Macs | Optional later port | Not an initial priority |

**Important:** Rust supports many CPU targets, but a working kernel and drivers must be developed separately for each architecture and often for each board. We make no blanket compatibility claims.

**Two systems, two names.** EvolOS is the same system on a PC, a tablet and a phone. There is no version of its own for touch or for a processor. What differs is the image, which contains only the drivers and cells for its device. Only EvolOS Embedded has a name of its own, because it is a system of its own.

**No tinkering.** Another device is plugged into a PC with EvolOS, which recognizes it, says honestly what is possible, installs after a person agreed, and helps to develop what is missing. This works in part for microcontrollers and is the condition for [tablets](https://github.com/Rothy/EvolOS/issues/36) too.

## 4. Reference architecture

### 4.1 Boot and kernel

- Own **Rust `no_std` microkernel**; UEFI boot first for x86-64.
- Architecture-dependent layer (HAL) for boot, interrupts, MMU, timers, CPU context switching and platform initialization.
- Small kernel **exclusively** for memory isolation, scheduling, IPC, process/task lifecycle and capability enforcement.
- Drivers, networking, file systems, package management, store client, MCP host and AI orchestrator live outside the kernel in **isolated userspace services**.
- **Narrow kernel interface:** Services know only a few basic operations:
  - start and stop a process
  - send and receive a message
  - share memory
  - grant, restrict and revoke a right
  - wait for a time or a device event
- **Test replaceability:** The same services should also run against a simulation of this interface on a development machine. The simulation is only for development and testing and is not a security boundary.
- **seL4 is the model** for the rights system and a possible alternative if our own kernel does not hold up. Our own kernel is not considered secure without independent review.
- Explicit ABI/IPC versioning and fault isolation; crashes of individual services should, as far as possible, not compromise the kernel.
- No GUI required. Initially a serial console; later a local TUI and an optional web or graphical interface.
- Secure boot chain and update/recovery concept as development goals, not as a claim for the first versions.

### 4.2 Cell model

A cell is the basic unit of execution, isolation and rights.

| Cell | Lifetime | Rules |
|---|---|---|
| **Session** | Until the conversation ends | Passes on at most its own rights |
| **Loop** | A fresh cell for each run | Only the task and intermediate state remain; limits on runtime, resources and cost |
| **Ability or app** (including AI-generated) | Code stays depending on activation; the cell starts on demand | Inherits **no** rights from the session that created it or from the view; the user grants them individually |
| **Server** (e.g. mail or game server) | Runs until the user stops it | Own data and limits; incoming connections only on explicitly approved ports and networks |
| **Service** (e.g. data, network, model) | Permanent | Small, reviewed and deterministic; AI only where it is the core of the task |

- **Execution:** WebAssembly by default. Native or especially risky code runs in a separate process or, where the hardware allows it, in a mini VM.
- **Rights:** Specific, time-limited and revocable, e.g. "read mail from Anna" instead of "mail access".
- **Disposal:** Session and loop cells are deleted after use. Results remain only if they are explicitly handed to a service.
- **Provenance:** Data carries its origin with it. Content from untrusted sources must not trigger a critical action without a policy check and, where necessary, user confirmation.
- **Communication:** Cells talk to each other only through explicitly granted channels.

**Example "Reply to Anna's mail":** The cell sees only Anna's mail, may reply only to Anna and is deleted afterwards. A manipulated mail could distort this reply but could not send anything to other recipients.

### 4.3 System services

- Hardware inventory and device detection (e.g. PCI vendor/device/subsystem/revision, USB IDs, board IDs).
- Virtual and physical devices, storage, file systems, network and time.
- Identity/capability service, secrets, audit log and consent for high-risk actions.
- Package and update management; transactional installation with rollback.
- Store discovery and artifact verification.
- Cell management: start, limit, stop and delete cells.
- WebAssembly host as the default runtime for cells, portable apps and MCP components; WASM is **not a replacement for native kernel or hardware drivers**.

### 4.4 AI runtime and orchestrator

**Principle:** The AI is a replaceable, isolated system service and not part of the kernel. It runs in its own cell and reaches the system only through defined interfaces. Local and external models answer behind the same interface, so each can replace the other. The user chooses one or combines several:

| Mode | Suitable for | Internet needed? | Notes |
|---|---|---|---|
| **Local** | PCs with enough memory (guideline: from 4 GB RAM, preferably 8 GB; to be confirmed by measurements) | No | Works without a network; small models, rather slow without a GPU driver |
| **Home network** | Older PCs, Raspberry Pi and other weak devices | No | Stronger models on another computer, e.g. via Ollama or a central Mistral server |
| **Cloud** | Especially demanding tasks | Yes | Optional; credentials, costs and data sharing must be approved explicitly |

- **No silent switch to the outside:** If a model fails, EvolOS may switch to another model that has already been approved, and it shows this. Switching from the local model or home network to the cloud always needs approval, either once or as a deliberately set rule.
- **Visible in the chat:** The user can always see which model is answering and whether data leaves the device or the home network.
- **Works without AI:** The chat starts even if no model is reachable and then offers setup and simple fixed commands. All basic functions of the system stay usable.
- **Finding models in the home network:** With the user's consent, a dedicated service searches only the user's own subnet for known model servers (e.g. Ollama on port 11434 or OpenAI-compatible APIs). An address can always be entered manually as well. How this works today: [ADR 0014](adr/0014-stronger-models-in-the-home-network.md).
- **Servers that are found are not automatically trusted:** The user confirms each server once. Its identity is stored where technically possible, and the user is asked again if it changes. Unencrypted connections are visibly marked. Answers from confirmed models are also only suggestions and receive no rights.
- An inference engine for GGUF models is one possible option; porting or adapting an existing engine requires runtime support in our own OS. We do not assume that `llama.cpp` runs on the new kernel without porting.
- The model router supports local models, remote computers (e.g. Ollama or compatible APIs), cloud/enterprise endpoints and future backends.
- Separation of **LLM suggestions** and **deterministic policy and execution decisions**. A small model must not make privileged decisions alone.
- Simple tasks run locally/offline where possible; more complex tasks can optionally be delegated to stronger models. Sending sensitive data outside requires explicit user approval.
- Model management: loading, unloading, memory limits, context budget, resource limits, fallback, cost and privacy policies.
- On hardware without enough memory, the system may run as a remote LLM client. Local inference is a goal for suitable devices, not a boot requirement for every platform.

#### One strong computer for the whole home

A weak device should have a good AI too, without anybody setting up much:

- **An EvolOS computer can host models for the others.** It serves one or several models. Every EvolOS in the home network finds it, asks its user once and uses it. It speaks the same format as Ollama, so other systems can use it too.
- **It can also be the gateway to the cloud.** The key for a cloud model then lies only on this computer, not on every device. Its owner decides which devices may use it, for which models, and how much they may spend.
- **Nobody is misled about where a question goes.** Each device shows when a question leaves the home, also when it goes through the gateway, and the user has agreed to that before.
- **Nobody needs a second computer.** An EvolOS alone can load the largest model its hardware holds, and use a cloud model directly.

Before that, EvolOS needs three things: connections that others open to it, a way for two devices to recognize each other, and a safe place for keys. The last one [exists](adr/0025-models-in-the-cloud-and-keys.md).

#### Choosing a local model

| Setting | What happens |
|---|---|
| **Automatic** (default) | EvolOS checks memory and processor and picks the largest size that runs smoothly |
| **Size** | The user chooses XS, S, M, L or XL at the start. Sizes the PC cannot hold are not offered |
| **Expert** | Model, quantization, runtime and endpoint are set by hand |

- **Sizes are stable, models are not:** A signed list names the recommended model for each size, with its source, hash, license and needs. It is maintained in one place and updated separately from the system, so a better model needs no new version of EvolOS.
- **First entries:** Qwen3-0.6B for XS and Qwen3-1.7B for S, the size on the stick today. M, L and XL follow after measurements on real PCs, which also set the limits between the sizes.
- **Updates stay under control:** EvolOS downloads a new model only with consent, verifies it and keeps the old one until the new one works.
- **Automatic stays local:** It never chooses an external model by itself.

### 4.5 MCP host

- EvolOS is an **MCP host/client** that can integrate local and remote MCP servers. MCP is a tool and context protocol, not a driver ABI and not a package format.
- Available MCPs can provide, for example, files, Git, databases, shell, browser, NAS, Azure, automation and store functions.
- Settings of EvolOS itself are described in the same form, so one bridge can offer them to programs outside: [ADR 0013](adr/0013-one-list-of-actions.md).
- Local and remote transports according to the supported MCP specification; versions and security requirements are negotiated explicitly.
- Explicit permissions, provenance, sandboxing, runtime limits, audit and, where necessary, user confirmation for each MCP.
- Treat untrusted tool output as data, not as instructions; protection against prompt injection and controls against data leaks.

### 4.6 Data storage and device cache

- **Primary storage:** Chosen by the user and replaceable, e.g. NAS (recommended), own server or cloud. Without another device, the user's own device can also run primary storage as a separate service; neither NAS nor cloud is mandatory.
- **Local cache:** Encrypted and can be rebuilt when needed. Important data can be pinned for use on the go.
- **Changes not yet transferred:** Until primary storage confirms them, they are the only original. They are kept in an encrypted outbox, visibly marked as "not backed up yet" and never discarded automatically.
- **Conflicts:** If several devices change the same data, both versions are kept; nothing is silently overwritten.
- **Always local:** System, device keys, network configuration and local models.
- **Data service without AI:** It can read, write, version and record provenance. AI cells receive only limited access and do not decide on deletion by themselves.
- **Encryption:** User data should leave the device only in encrypted form, so that the storage provider cannot read it. Destinations approved by the user, such as remote LLMs, must be handled separately.
- **Devices:** Each device can be blocked individually. This cannot bring back data that has already been decrypted or copied.
- **Users are optional:** EvolOS works without a user. An owner can [switch on user mode](https://github.com/Rothy/EvolOS/issues/30) or require it. Then each user has an own encrypted space with an own file of keys, opened by a [paired device](https://github.com/Rothy/EvolOS/issues/33) or a [phone](https://github.com/Rothy/EvolOS/issues/34) instead of a password every day. Not built yet.
- **Backup:** A cache is not a backup. Primary storage needs an independent second copy.

### 4.7 Abilities and views instead of apps

**EvolOS has abilities that appear where they are needed.** "Read PDF" is the same ability in chat, mail and the file view.

| Building block | Purpose | Example |
|---|---|---|
| **Subject** | Area with a shared core, so that not every ability rebuilds it | Document, image, mail |
| **Ability** | Exactly one thing EvolOS can do within a subject | Read PDF, edit PDF, sign PDF |
| **Contract** | Versioned common standard for an ability's inputs, outputs, rights and tests | "Read PDF" must not change anything |
| **Element** | One way to show something | Text, button, list, preview |
| **Style** | One look for the whole computer | Colors, fonts, measures |
| **View** | Elements and abilities put together for a task; can be adapted, saved and shared | Chat, write a letter, process mail |

Why the blocks are cut this way, and which of them get a cell, is in [ADR 0006](adr/0006-abilities-elements-views.md).

- **From a wish to a view:** The AI clarifies the details with the user, describes the process and picks a view. It searches for elements and abilities that fit and builds only what is missing, see [section 6](#6-ai-assisted-builder-find-create-test-share).
- **One ability, one standard, replaceable implementation:** The user sees one "Read PDF". Behind it, a replacement remains possible, for example after a security flaw or as an economical variant for weak devices.
- **The interface stays local:** Neither abilities nor views bring their own design. They name the elements they need, such as "selection", "text field" or "preview". The system displays them to suit the device, settings and accessibility needs. Special cases such as drawing canvases receive a limited area.
- **Requests via chat:** The LLM translates the wish into a catalog search and suggests matches. The deterministic policy decides on installation and rights, with user confirmation where necessary. The same search can also be used without an LLM.
- **Activation:** *Once* (only for this task), *for this document or project* or *permanently*. Afterwards the cell and its rights are removed; the verified code may stay in the cache for offline use.
- **Open data:** Documents do not belong to a subject. They are stored in open, versioned formats and remain readable without the ability that was used. Unknown content is preserved and not silently deleted.
- **Isolation:** Each ability runs in its own cell and sees only the data handed to it. A spell checker, for example, needs neither network access nor access to other documents.
- **Websites are views too:** There is no browser. A website fills the screen, stays in the menu like any other view, and has the line to the AI below it. Its engine runs in a cell without rights behind a contract of its own, so it can be replaced ([ADR 0036](adr/0036-web-pages-as-views.md)). The goal is that a website can do everything here that it can do in a browser, as far as possible. Searching and simple logins work, and JavaScript and cookies if a person allows them for a page. Large sites are next, see [issue 19](https://github.com/Rothy/EvolOS/issues/19).
- **One interface for keyboard, mouse and touch:** It follows what is there at the moment. Without a keyboard, one appears on the screen. The elements take care of it, not each view. Not built yet, see [issue 35](https://github.com/Rothy/EvolOS/issues/35).
- **Servers:** Mail, game and other servers run permanently in the background and offer services over open protocols. They are operated through abilities and views. So there are mail servers and mail abilities, but no closed mail program in the style of Outlook.
- **Apps as the exception:** Games, special software and programs that cannot yet be split up sensibly remain possible as a standalone `app`. They also run in cells and store user data in open formats where possible. What others could reuse should gradually become an ability, until no app is needed for it. Games and other 3D applications are the long-term test of whether EvolOS can run everything, see [Later](#later-proposals-not-approved).

### 4.8 Programming languages

| Part | Language | Status |
|---|---|---|
| Kernel, drivers and system services | Rust; assembly only where the hardware requires it | Exists |
| Abilities, servers and apps | Free choice, as long as the language compiles to WebAssembly and fulfills the contract, e.g. Rust, C/C++, Go, C# or AssemblyScript | Planned |
| Views | A description. A strong model adds processes in a part of JavaScript, which EvolOS runs in its own interpreter | Exists for views that a model builds, [as one description](adr/0020-views-by-the-model.md) or [in parts](adr/0026-views-in-parts.md). The chat and Setup are still programs |
| Build and test scripts on the development machine | Python | Exists |

- **Rust is the default for the AI builder:** The compiler finds many errors early. This replaces neither tests nor review and approval.
- **Keep `unsafe` small:** Such code is unavoidable in the kernel and in drivers. It is limited, justified and reviewed separately.
- **Python and JavaScript are possible,** but usually have to bring their runtime with them. This makes small abilities larger and slower.
- **Existing programs do not run automatically:** They must be recompiled and often adapted.

## 5. Federated store ecosystem

The **default store is only an entry point for discovery**. Users can replace it, combine several stores, host their own or work entirely locally. Federation does not mean that trust is transferred automatically.

### 5.1 Package classes

- `driver`: native hardware drivers, hardware IDs, firmware requirements, ABI and permissions.
- `ability`: a single ability within a subject; refers to a contract.
- `element`: one way to show something, for all views.
- `contract`: versioned contract with interface, required rights and conformance tests.
- `view`: shareable view; refers to elements and abilities, and may bring processes that only calculate. It never brings its own rights.
- `server`: permanently running server service with protocols, ports, data needs and resource limits.
- `app`: standalone native or WebAssembly application for exceptions such as games.
- `mcp`: MCP servers, tools, configurations and capability requirements.
- `model`: model weights, tokenizers, metadata, licenses and runtime requirements.
- `agent` / `workflow`: agent configurations, abilities, workflows and dependencies.
- `system`: versioned system services and updates with an especially strict trust policy.

### 5.2 Store functions

- Discovery, search, dependencies, hardware/ABI compatibility, license and provenance information.
- Manifest, content hashes, signatures, maintainer identity, SBOM and reproducible build provenance.
- Version resolution, trust policies, revocation, security advisories and rollback.
- Several registries with priorities and conflict handling; local cache and offline mirror.
- Private/enterprise stores, decentralized or community stores; no lock-in to one operator.
- Publication of source code, tests and build recipes, as far as legally possible.
- Store access optionally through an MCP server; package downloads and artifact verification through suitable dedicated protocols and clients.

### 5.3 Example manifest (illustrative, not a binding schema yet)

```json
{
  "schema_version": "0.1-draft",
  "id": "community.example.virtio-net",
  "version": "0.1.0",
  "kind": "driver",
  "targets": ["x86_64-evolos"],
  "device_matches": [{"bus": "virtio", "device": "net"}],
  "kernel_abi": "0.1",
  "capabilities": ["device.virtio-net", "network.interface"],
  "source": "https://example.invalid/source",
  "artifact_sha256": "<64-hex-digits>",
  "signature": "<detached-signature-reference>",
  "license": "<SPDX-identifier>"
}
```

The example is deliberately not installable. Signatures, device identities and permissions must be formally specified before productive use.

### 5.4 Service catalog: shared instead of a hundred copies

The catalog answers "What can EvolOS do, and who provides it?". It is organized by **subjects and abilities**, not by product names or vendors.

**Filled automatically**

- Each device creates its catalog from the signed manifests of the stores the user has chosen. There is no mandatory central authority, and the most recently loaded state can be used offline.
- On publication, the contract, rights, license, provenance and test results are recorded by machine. Self-declared and independently verified information can be told apart.
- An AI may describe and translate entries and report possible duplicates. It does not decide on acceptance, merging or trust.
- Unmet wishes can be published voluntarily as demand, without chat or document content. This shows the community what is missing.

**The path of a new ability**

1. **Search:** Does the ability already exist?
2. **Combine:** Can it be assembled from existing abilities?
3. **Improve:** Can an existing ability be extended? Then a change proposal goes to its maintainer.
4. **Build new:** The builder starts only if nothing fits. Anyone who publishes a similar ability briefly explains why it is needed.

**Why developing together should pay off**

- By default, the chat suggests **one** suitable ability. Alternatives are always visible and selectable.
- The selection follows open criteria such as conformance tests, security reviews, maintenance status, required rights and accessibility. Paid placement is ruled out; users and stores can set their own rules.
- Whoever improves an existing ability reaches its users immediately. Contributions remain traceable by name and should count when community fund money is distributed.
- Several implementations of the same contract are interchangeable, for example a fast one and an especially economical one. Users switch without losing data.

**Protection against a new monopoly**

- Contracts and the shared cores of subjects are managed openly and not controlled by a single vendor. Whoever defines what "Read PDF" means and which implementation is the default has influence; these decisions must therefore be public and open to challenge.
- Orphaned abilities can get new maintainers through a transparent procedure. The user is shown new maintainers and additional rights; more rights require new consent.
- Anyone may fork within the terms of the license or run their own store. **This can reduce duplicate work, but not prevent it completely.**

## 6. AI-assisted builder: find, create, test, share

Example: A user has a graphics card without a matching EvolOS driver.

1. **Identify:** Clearly identify the device and revision.
2. **Search:** Search local, private and federated stores for matching, compatible, trustworthy drivers.
3. **Assess:** Check documentation, license, existing source code, firmware needs and realistic feasibility.
4. **Develop:** Start an isolated AI build job only with the user's explicit consent. Prefer existing components over reinventing them. New code is written in Rust by default.
5. **Verify:** Static analysis, ABI/capability check, unit and integration tests, emulation, fuzzing, reproducible build and independent review; additional tests on real hardware.
6. **Approve:** Install new native drivers only under a strict policy, preferably in isolated userspace; no automatic privileged execution of AI code.
7. **Share:** After a license/IP check, the user can voluntarily publish source code, tests and artifacts in a store of their choice.
8. **Develop further:** Other device variants can receive their own compatible versions.

**Limit:** AI alone cannot solve a missing proprietary GPU or cellular driver. Without documentation, permitted firmware and hardware access, the task may be unsolvable. Bypassing signature or boot security mechanisms is not a standard function.

[ADR 0007](adr/0007-use-proposes-people-decide.md) describes how use develops EvolOS and where a person decides. The rules for drivers are in [drivers/README.md](../drivers/README.md).

The same procedure applies to elements, views, abilities, servers, apps, MCPs, workflows and system services. For abilities, the path from the service catalog comes first: search, combine, improve, and only then build new. AI-generated abilities, servers and apps receive their own cell and inherit no rights from the session in which they were created. For system updates, review, signed releases and rollback are mandatory.

## 7. Security and trust model

- Microkernel and the smallest possible trusted computing base.
- Capability-based authorization and real memory/process isolation.
- Cells to limit damage: start without rights, limit rights in time, delete session and loop cells after use.
- Track the provenance of data across cells and storage.
- WebAssembly protects only as well as its compiler and runtime; consider side channels (e.g. Spectre) separately.
- Drivers and MCPs without kernel privileges by default; explicit hardware/DMA boundaries, IOMMU where available.
- Signed artifacts, verifiable provenance, hash pinning and controlled trust anchors.
- No uncontrolled installations from third-party stores; different trust levels and local policies.
- Authenticate network endpoints; store secrets securely; use secure transport encryption as soon as network functions exist. Exception: model servers in the home network that the user has confirmed and that have no encryption or login (e.g. Ollama in its default configuration) are allowed but marked as unprotected.
- Treat prompt injection, supply chain attacks, malicious MCP tools, and model and package manifests as threats.
- Separation of build sandbox, test environment and production system.
- Reproducible tests in QEMU before real hardware; real devices only with a backup/recovery path.
- Publish security claims only after verifiable tests or audits.
- Watch Rattle/AnTT and other formal verification approaches and evaluate them for selected components; **Rattle is currently experimental and not a production requirement**.

## 8. Community, licenses and funding

### Permanent commitment

Using the operating system and its basic local functions remains free for end users. Users may connect their own stores and work without being forced to use central services.

### Open source and commercial participation

- **Licenses:** The operating system is licensed under GPL-3.0-or-later so that nobody can turn it into a closed version. Interfaces, SDK, schemas and contracts are licensed under Apache-2.0 so that abilities, servers and apps can use any license, including a commercial one. Texts and images are licensed under CC-BY-4.0. Details: [LICENSING.md](../LICENSING.md).
- **The operating system is free, not necessarily everything around it:** Hosting, support and individual servers or abilities may cost money. They remain optional; EvolOS must work without them.
- A blanket mandatory revenue share for **every** commercial use is incompatible with OSI open source principles. The project must not hide this contradiction behind unclear license wording.
- Binding revenue shares are instead possible for **commercial offers used voluntarily**: official marketplace, hosted AI builds, enterprise services, certification, support, partnerships and corresponding separate contracts.
- Private or alternative stores must not be blocked artificially just to enforce fees.
- Possible examples, not yet decided: 5% marketplace fee, 2 to 5% for selected commercial services; **no fixed prices or obligations**.
- A transparent community fund is the goal; illustrative distribution: 50% maintainers/developers, 25% infrastructure/security, 15% new projects, 10% administration. Not decided yet.
- Examine community governance or a foundation in the long term; this document causes **no automatic transfer of copyright**.
- Document contributor rules, trademark rights, governance, code of conduct, security disclosure and funding separately.

## 9. Development steps and acceptance criteria

The order is not strict. The local model of phase 4 came before the network of phase 2, see [ADR 0003](adr/0003-local-model-before-network.md).

### Phase 0: Architecture and toolchain

- ADRs for kernel model, kernel interface, cell model, boot, IPC, ABI, capability system, data storage, model of abilities and views, package schema, model router and license strategy.
- Reproducible Rust build environment and QEMU test harness.
- Documented threat models and hardware/firmware assumptions.
- **Done:** CI can build a minimal kernel and start an automated boot test.

### Phase 1: Own bootable OS

- x86-64 UEFI, own Rust `no_std` kernel, serial output, exception/panic handling, memory management, timer, simple scheduler/IPC.
- No dependency on a Linux/BSD kernel in the **target image**.
- **Done:** QEMU boots reproducibly to the chat; the kernel reports its version and hardware inventory; tests detect panics and timeouts.

### Phase 2: Isolated services and network

- First cells as isolated userspace processes; the same services also run in the simulation of the kernel interface.
- Capability IPC, VirtIO network driver, minimal network stack, secure remote communication.
- First signed example package with installation, restart and rollback.
- **Done:** The QEMU guest communicates with a local test server; unauthorized access is verifiably denied; a cell without rights reaches neither the network nor other cells.

### Phase 3: Remote LLM and MCP

- Session and loop cells, WebAssembly host.
- Search for model servers in the user's own subnet, confirmation by the user and manual entry of an address.
- Console, LLM adapter, deterministic router, first MCP client and local MCP test server.
- No credentials in the image; manage secrets and egress explicitly.
- **Done:** The user makes a request, receives an answer from a configured remote LLM and can run an approved MCP tool call; forbidden calls are blocked. A model server in the test network is found but used only after confirmation.

### Phase 4: Local LLM

- Port a suitable compact inference runtime, load a small quantized model, measure offline chat and tool calling.
- Measure memory and speed on real PCs and derive the sizes XS to XL from it.
- Detect the hardware, choose the size automatically or by hand, and read the signed list of recommended models.
- Serve the models of one EvolOS computer to the others in the home network, first without the cloud.
- **Done:** Chat works without a network on a defined reference machine; tool calls are controlled by the host. If the model in the home network fails, the local model visibly takes over; no data is sent to the cloud without approval.

### Phase 5: User data and device cache

- Data service, encrypted cache, outbox, versioning and a first backend for primary storage.
- **Done:** Two QEMU guests of the same user see the same data; offline changes are transferred after reconnecting; a conflict keeps both versions; deleting a fully synchronized device causes no data loss.

### Phase 6: Federated store, service catalog and builder

- Store protocol, manifest schema, signatures, several sources, offline cache, conflict resolution and trust policy.
- Service catalog from at least two stores; as a first proof, a small subject "text" with an open format, two abilities and a view assembled from them.
- AI builder as a **separate**, isolated development service; first demo with a simple VirtIO device or a harmless WASM application.
- **Done:** Search for, verify, install and roll back a package from a chosen store; a generated package is shared only after tests and as the person [allows](adr/0024-sharing.md#sharing-is-on-at-first). An ability requested via chat is activated once and then removed along with its rights; the document remains readable. The same ability works in two different views. Two implementations of the same contract are interchangeable.

### Phase 7: Physical hardware and other architectures

- Test an older Intel Mac (preferably a Mac mini 2012) via USB without overwriting an existing installation.
- ARM64 port on a documented board; later RISC-V and selected mobile devices.
- **Done:** For each platform, a reproducible boot and hardware test report, known limitations and recovery instructions.

### Remote operation, decided on 2026-12-29

Every manager of a [unit](adr/0051-units.md) sees the state of its computers, updates and restarts them, shows their screens and operates them completely. [ADR 0073](adr/0073-operate-another-evolos.md) says how. State, orders, the screens, and mouse and keyboard are built, and [this is what is tested](adr/0073-operate-another-evolos.md#what-is-tested). Next is a try with two real PCs.

- **Joining is the only hurdle.** After that, nobody types or confirms anything, unless the computer wants to be asked.
- **Several managers work at the same time.** In a company, most computers are only operated.
- **Cells of its own.** They exist only during a session and reach neither files nor the model.
- **Later:** computers outside a unit, the way through the cloud, and a stick that is worthless when it is lost.

### Robots, decided on 2027-01-01

A person says what should move and what they have, and the AI helps to build it: a small car, a camera that turns, a boat, and a small drone with a flight controller of our own. What keeps it safe always runs on the robot, and the AI only gives goals. [ADR 0082](adr/0082-robots.md) has the decision and its limits. It comes after the strands that are already being built.

### Later: proposals, NOT APPROVED

EvolOS should one day run portable apps, 3D applications and existing software, and stay independent, secure and open to everyone. These proposals show a way. They change neither the phases above nor the [next work packages](#next-work-packages), and nobody should build them yet.

| Proposal | Decision | Earliest start |
|---|---|---|
| [WebAssembly runtime](architecture/wasm-runtime-proposal.md) | [ADR 0009](adr/0009-webassembly-runtime.md) | With the WebAssembly host of phase 3, after the first ability with a contract |
| [GPU service and EvolOS Graphics API](architecture/graphics-api-proposal.md) | [ADR 0010](adr/0010-gpu-service-and-graphics-api.md) | Drawing on the processor after phase 3, a real GPU in phase 7 and after the IOMMU |
| [Existing software](architecture/application-compatibility.md) | [ADR 0011](adr/0011-existing-software-without-guest-systems.md) | After phase 5, because programs need files |

Each proposal has its own milestones, and each milestone needs its own approval. What today's work should keep in mind is in [ADR 0012](adr/0012-keep-the-way-open.md).

**We deliberately make no promises about time.** Our own network, driver and inference ecosystem can take considerably longer than a simple kernel prototype.

## 10. Working instructions for agents

The rules for coding agents are in [AGENTS.md](../AGENTS.md).

### Next work packages

1. A first ability with a contract and its own cell, to try out the central idea. It describes itself like the [actions](adr/0013-one-list-of-actions.md) that the model can already ask for.
2. Reports from real PCs for the drivers of Intel network cards, [up to one gigabit](../drivers/net/e1000e/driver.toml) and [with 2.5](../drivers/net/igc/driver.toml), then drivers for more devices, chosen by the [lists of hardware](usb-stick.md#see-your-hardware) that people send.
3. [Drivers that EvolOS builds itself](adr/0033-drivers-built-on-evolos.md). A [driver can be a program](../drivers/README.md#a-driver-as-a-program), and the one for PS/2 works in QEMU. In the [workshop](adr/0035-workshop-for-drivers.md), a strong model writes such a program for a USB device or [almost every PCI device](adr/0069-drivers-for-pci-without-vt-d.md), a [reviewer](adr/0062-reviewer-for-drivers.md) checks it, a person tries it, and EvolOS [keeps it](adr/0037-drivers-that-stay.md) for the device, which works in QEMU. A person can [share it](adr/0038-shared-drivers.md), and a pull request is made of it. Next is a real model with a real device.
4. [Drivers from the internet](adr/0017-drivers-from-the-internet.md), so that a new one does not mean writing the stick again. EvolOS [loads one from a signed list](adr/0054-drivers-from-a-signed-list.md) for a device on USB or [inside the PC](adr/0075-listed-drivers-for-pci.md), which works in QEMU. Next are a first real driver in the list and other publishers that a person can trust.
5. [Installation on an NVMe disk](adr/0047-install-on-a-disk.md) works on a real PC, never without a clear yes, and so do [updates](adr/0049-updates.md) from GitHub. Next are reports from more PCs, disks with blocks of 4096 bytes and SATA disks.
6. Views: they [stay in a menu](adr/0034-views-that-stay.md), and next they keep what a person typed into them. Also more [ready-made ones](adr/0022-ready-made-views.md), better free building with the model on the stick, a cell for each view [in parts](adr/0026-views-in-parts.md), and more abilities for them than the time.
7. Hardware reports for version 0.2 from more PCs.
8. [EvolOS Embedded](adr/0029-evolos-embedded.md): the [first firmware](../embedded/README.md) works over a cable, joins a Wi-Fi network and answers its owners there. It takes [signed updates](adr/0028-updates-for-devices.md) and goes back if one fails. It [finds sensors and a screen](adr/0031-parts-on-a-bus.md) on its bus, and [runs rules](adr/0046-desired-and-reported.md) by itself. Devices can [talk to each other](adr/0050-devices-talk-directly.md) directly. If several EvolOS manage a device, it [obeys only one of them](adr/0051-units.md). EvolOS [recognizes](adr/0032-devices-over-usb.md) a chip over USB, pairs it and manages it over the network. It [installs new firmware](adr/0055-firmware-from-evolos.md) from its stick on them, if a person allows it. It [introduces two devices](adr/0050-devices-talk-directly.md#how-evolos-introduces-them) to each other, which works in QEMU. It puts the first firmware on an ESP32-C3 [during an analysis](adr/0071-one-helper-for-old-devices.md#making-the-helper), which works in QEMU. Next are rules in EvolOS, and installing the first firmware from the page of the devices, also on an ESP32, or from a website.
9. [Units](adr/0051-units.md): several EvolOS manage the same devices, one is active, and the others can take its place. A unit can be started, others can join it and keep a copy, and each of them can take over. A person can change the devices on each of them, also at the same time as somebody else, [as long as the active one answers](adr/0051-units.md#what-is-built-of-this). The devices obey only the active one. This comes before automations, because these depend on it. The code for active and passive is [a library](../sdk/unit). It is [one standard](adr/0056-automation-beside-devices.md#active-and-passive-once-for-all) for every part that needs it: Automation follows the devices and can run on another EvolOS of the unit. Every manager sees how another computer of the unit is, restarts it, operates it and [updates it](#remote-operation-decided-on-2026-12-29). Next is a try with two real PCs.
10. [Get to know a device in stages](adr/0053-get-to-know-a-device.md): recognize more of what is plugged in, also old devices, observe it, use it, and replace its software only where that makes sense. For [old devices](../upcycling/README.md) without USB, [an analysis with photos](adr/0068-upcycling.md) leads there. The first one is the Raumfeld Connector 2, whose start is built and waits for a try on a real device. An ESP32 becomes [the one helper](adr/0071-one-helper-for-old-devices.md) that measures and listens there. EvolOS makes it from a new board and uses it in an analysis, which works in QEMU. Next is a try with a real old device.
11. [Automation](adr/0052-automation.md): plug something in, answer one question, and it works, with a card and alerts that nobody finds annoying. Not a list of rules. Automation is [a part of its own beside device management](adr/0056-automation-beside-devices.md). It shows itself [as a net](adr/0057-the-net-of-automations.md), takes a plain sentence without a model, and says [how it is now in the rooms](adr/0052-automation.md#the-view-builds-itself), in views that a sentence changes. A view can be [the only thing on the screen](adr/0058-views-on-devices.md#what-is-built). It [makes tasks](adr/0059-monitoring-and-tasks.md) of sensors that have gone silent. All of this works in QEMU. Next are views on other devices, automations that run on the device itself, and a try with real devices at home.
12. After that, [other centers](adr/0048-home-automation.md) such as Home Assistant, ioBroker and FHEM: EvolOS connects them, shows and switches their things, shows their rules next to its own, and moves them one at a time. The community can write [adapters](adr/0056-automation-beside-devices.md#connecting-other-systems) for more systems.
13. [Sound](adr/0074-sound.md): a first tone, then one mixer that stays simple with one headset and is enough for a broadcast. After that, a player for music and films.
14. [Parts that come when somebody needs them](adr/0080-parts-that-come-when-needed.md): a small base, and a section in Setup that installs and removes the rest. Later, the AI can do the same. The player is the first part, and it works in the tests on a PC. Next is the AI, then the files.

## 11. Repository structure

[CONTRIBUTING.md](../CONTRIBUTING.md#where-things-go) shows the folders. [ADR 0005](adr/0005-folders-by-function.md) explains them. A new folder starts with its first content:

| Planned | For |
|---|---|
| `boot/`, split by processor | ARM64 and RISC-V |
| `services/` for user data, store and MCP | One folder for each service |
| `runtimes/wasm/` | WebAssembly for abilities and apps |
| `schemas/` | Manifests and the description of views |
| `docs/threat-model/`, `docs/hardware/` | Security model and tested devices |

## 12. Open decisions

- Final project name and trademark strategy.
- Legal review of the license combination and exact wording for programs that only use the published interfaces; before the first stable interface at the latest.
- Exact kernel/userspace process model, IPC, ABI, capability representation and update/recovery design.
- Criteria for replacing our own kernel with an alternative such as seL4.
- Cells: granularity of rights, rules for user confirmations, presentation of data provenance and use of mini VMs.
- Login and keys: how a paired device or a phone delivers a part of the key. How the file of keys is written safely is decided in [ADR 0070](adr/0070-keys-at-the-start.md). The direction is in [issue 30](https://github.com/Rothy/EvolOS/issues/30): a long random passphrase opens the space and is the way back after the loss of all devices. A solution without a mandatory account is a requirement.
- Data storage: synchronization protocol, first backend and search over encrypted data.
- Limits between the model sizes XS to XL, based on benchmarks, and who maintains and signs the list of recommended models.
- Network/TLS/crypto libraries and porting strategy.
- MCP specification version and host security profile.
- Package format, signature/trust root system, store federation protocol and decentralized discovery.
- WASM runtime, host API, 3D graphics and existing software, see the [proposals](#later-proposals-not-approved), and the languages that get an SDK first.
- Abilities and views: size of individual abilities, open document formats, language for contracts, how [views of the model](adr/0020-views-by-the-model.md) use abilities, and how several abilities work together in the same document.
- Service catalog: management of contracts, criteria for the default selection, detection of duplicates and handover of orphaned abilities.
- Servers: opening ports, reachability from the internet and operation on devices that do not run permanently.
- Governance and community fund structure; revenue shares only for agreed services.
- First physical test hardware and permitted firmware.
- Whether, and under which approval rules, AI may later update system services itself.

## 13. What EvolOS explicitly does not promise

- No automatic support for all GPUs, smartphones or Macs.
- No guarantee that AI can create proprietary drivers without documentation.
- No security through Rust, WebAssembly, signatures or formal proofs alone.
- No complete protection against prompt injection: cells limit the damage but do not prevent misuse of rights already granted.
- No automatic portability of native drivers through WASM.
- No universal commercial fee under an OSI-compliant license.
- No fully local LLM on every tiny device.
- No ban on competing solutions and no guarantee that nothing is ever developed twice.
- No production readiness before audits, tests and documented hardware validation.

## 14. Definition of long-term success

A user can start EvolOS on supported hardware, interact with a model on the device or in their own network without vendor lock-in, use other models and MCPs safely, access their data from all of their own devices, assemble views from shared abilities via chat, obtain software and drivers from federated stores of their choice, and have missing components developed with the help of a controlled AI builder. The community can review, improve and share these results transparently. The system remains free for end users, while voluntary commercial offers fund its sustainable development.
