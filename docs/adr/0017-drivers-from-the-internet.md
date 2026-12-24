# ADR 0017: Drivers from the internet, trusted by signature

- **Status:** Proposed
- **Date:** 2026-12-24

## Context

Every driver is on the stick today. A new one means writing the stick again. Some future drivers also need large files from the maker of the device. EvolOS should fetch what a PC needs, once it is online, and stay safe if a server, an account or the way there is taken over.

A driver is no ordinary program. It controls a device, and most devices can read and write the memory of the PC by themselves. EvolOS does not limit that yet. So a bad driver could do anything.

## Decision

**The stick keeps what a PC needs to start and to get online:** screen, input, USB, disks and network. Everything else can be fetched.

**GitHub Releases hold the files.** The project already lives there, downloads need no account, and we run no server of our own.

**One signed list says what exists.** For each driver it names the version, the devices, the rights, the interface it was built for, the size and the SHA-256 of the file. It is signed with Ed25519, and EvolOS contains the public key. The list has a number that only grows, and EvolOS never goes back to a smaller one.

**The signature decides, not the place.** A file from anywhere is good if it fits the signed list. So a mirror, a store of somebody else or an own server can follow without a new way of trust.

**The private key never goes to GitHub.** A person signs on their own computer. Whoever takes over the account or the build there still cannot publish a driver.

**A person agrees to each driver** and sees the device and the rights first. EvolOS proposes, and never installs unasked. The model can only propose too.

**Three cells share the work:**

| Cell | Does | Cannot |
|---|---|---|
| `network` | Opens connections to a short fixed list of servers in the internet, port 443 only | Read what is sent |
| `fetcher`, new | TLS, HTTP and the pieces of the file | Open a connection by itself, start anything |
| `manager` | Checks signature, number, size and SHA-256, and starts the driver with the rights from the list | Reach the network |

The fetcher reads the data of strangers and has no rights. The part that gives rights checks the signature itself and believes nobody.

**TLS 1.3 with [rustls](https://github.com/rustls/rustls),** cryptography from [RustCrypto](https://github.com/RustCrypto/rustls-rustcrypto) and the certificates that Mozilla trusts. All of it is Rust and builds for our cells without an operating system. Models in the cloud will use the same way later.

**In this order:** TLS first, then the signed list, then starting a fetched driver.

## Alternatives

- **An own server.** More control, but somebody has to pay for it, run it and protect it. The signature lets us move there at any time.
- **Everything on the stick.** All drivers together are half a megabyte today, so space is no reason to change. New drivers without writing the stick again are.
- **Trust GitHub and TLS alone.** Then one stolen password is enough to run code on every PC.
- **Graviola or ring for the cryptography.** Both are faster and better tested. Graviola needs a processor from about 2014 on, and EvolOS wants to run on older ones. Ring needs a C compiler for every build.

## Consequences

- The provider from RustCrypto is young and calls itself not ready for production. TLS protects the way, the signature protects the PC. Before secrets such as keys for the cloud go through it, we decide again.
- Certificates need the date. The boot loader has to ask the firmware for it. If the clock of the PC is wrong, EvolOS says so.
- TLS needs numbers nobody can guess. On a processor that offers none, EvolOS does not connect.
- Whoever holds the private key carries a lot of trust. Where it is kept, and who can replace it, has to be settled before the first release.
- The version of the interface between cells starts to matter, because parts are no longer built together.
- A fetched driver stays on the stick like the settings, see [ADR 0015](0015-save-on-the-stick.md), so that it works offline the next time.
