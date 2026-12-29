# ADR 0008: The network explains itself instead of being configured

- **Status:** Accepted, provisional
- **Date:** 2026-12-23

## Context

Other systems configure a network with files, forms and tools such as `ping`. When it fails, the user has to know which part to look at. EvolOS has a chat with a model, so it could do better: notice what is wrong, say it in plain words and help to fix it.

But a small model invents facts and addresses, and a wrong address cuts the PC off. The network must also work for people who run EvolOS without a model.

## Decision

**Fixed rules find out, the model explains, a person decides.**

- The network needs no settings. It asks for an address (DHCP) and checks the way into the internet step by step: cable, address, router, names, connection. The first step that fails is what the user sees, with what to do about it.
- The rules and their texts work without a model.
- The chat gives the measured facts to the model only with a question about the network. The model answers from them.
- The model may propose settings. Fixed rules read the proposal, refuse any address that is neither in the question nor among the facts, and show it. Nothing changes until the user agrees.
- Settings can also be written directly: `set address 192.168.1.50/24 router 192.168.1.1`.

**Two cells.** The driver knows the card and nothing about addresses. The cell `network` knows addresses and has no access to hardware. The chat sees only the result and cannot send anything into the network. The model has no connection to it.

**Frames travel as messages.** Shared memory between driver and network would be faster, but it needs rules for two sides that write at the same time. We add it when a measurement shows the need.

**[smoltcp](https://github.com/smoltcp-rs/smoltcp) for the protocols.** It is written in Rust, needs no operating system and has a permissive license. An own stack would repeat years of work on edge cases.

**VirtIO as the first card.** Every check can test it in QEMU. For real cards we go by what hardware reports show, since the network view shows the numbers of a card. The first report named an Intel I219, so the second driver covers its whole family.

## Consequences

- To check the connection, EvolOS looks up `example.com` and opens a connection to it on port 443 without sending any data. It does this until it succeeds, and then only when the user asks, the network changes or a connection into the internet fails. With several cards, it does this on [each line](0064-several-lines-at-once.md).
- A login page, as in hotels, can look like the internet.
- Settings are saved as described in [ADR 0015](0015-save-on-the-stick.md).
- IPv6 works only inside the own network. Wi-Fi came later, see [ADR 0066](0066-wi-fi.md). Encryption (TLS) came later, see [ADR 0017](0017-drivers-from-the-internet.md). Connections for models in the home network came later, see [ADR 0014](0014-stronger-models-in-the-home-network.md).
- The driver can reach all memory, like the USB driver, except where [VT-d limits it](0060-devices-reach-only-their-memory.md). For drivers that we have reviewed this is acceptable for now. Drivers by strangers need the IOMMU first, see [ADR 0005](0005-folders-by-function.md).
