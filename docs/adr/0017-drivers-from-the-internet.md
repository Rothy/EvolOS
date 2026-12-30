# ADR 0017: Drivers from the internet, trusted by signature

- **Status:** Accepted on 2026-12-27. Built for one publisher and for devices on USB and PCI, see [ADR 0054](0054-drivers-from-a-signed-list.md) and [ADR 0075](0075-listed-drivers-for-pci.md). Choosing other publishers is not built
- **Date:** 2026-12-24

## Context

Every driver is on the stick today. A new one means writing the stick again. Some future drivers also need large files from the maker of the device. EvolOS should fetch what a PC needs, once it is online, and stay safe if a server, an account or the way there is taken over.

A driver is no ordinary program. It controls a device, and most devices can read and write the memory of the PC by themselves. EvolOS does not limit that yet. So a bad driver could do anything.

## Decision

**The stick keeps what a PC needs to start and to get online:** screen, input, USB, disks and network. Everything else can be fetched.

**GitHub Releases hold the files.** The project already lives there, downloads need no account, and we run no server of our own.

**Everybody signs only their own drivers.** Nobody holds a key for everything. Whoever publishes drivers has an own key (Ed25519) and an own signed list. For each driver it names the version, the devices, the rights, the interface it was built for, the size and the SHA-256 of the file. The list has a number that only grows, and EvolOS never goes back to a smaller one.

**The person in front of the PC decides whom to trust.** EvolOS shows who signed a driver, asks before it trusts somebody new, and forgets them when told to. No publisher can speak for another one.

**The project is one publisher among them, and no single person can sign for it.** EvolOS comes with the keys of its maintainers, and the list of the project counts only with the signatures of two out of three. Two of them can also replace a lost or stolen key. Until there are three maintainers, each of them publishes under their own name. The maintainer decided on 2026-12-27 to sign alone until then, on their own PC. [ADR 0049](0049-updates.md) uses this for EvolOS itself.

**The signature decides, not the place.** A file from anywhere is good if it fits a signed list. So a mirror, a store of somebody else or an own server can follow without a new way of trust.

**Signing costs nothing.** The key is a file with a passphrase, made and used with `ssh-keygen`, which comes with Windows, macOS and most Linux systems. It is a key only for EvolOS, not the one for the login at GitHub. EvolOS reads this format of signatures, so publishers need no program of ours. Whoever has a hardware key may use it, nobody has to.

**A spare key exists from the first day.** A publisher makes two keys and publishes the public half of both. The spare one lies offline, for example on a USB stick in a drawer. It signs only one thing: which key follows the old one. So a lost or stolen key is replaced without asking everybody again.

**No private key goes to GitHub.** People sign on their own computers. Whoever takes over the account or the build there still cannot publish a driver.

**A person agrees to each driver** and sees the device, the publisher and the rights first. EvolOS proposes, and never installs unasked. The model can only propose too.

**Three cells share the work:**

| Cell | Does | Cannot |
|---|---|---|
| `network` | Opens connections to a short fixed list of servers in the internet, port 443 only | Read what is sent, because it is encrypted |
| `fetcher`, new | TLS, HTTP and the pieces of the file | Open a connection by itself, start anything |
| `manager` | Checks signatures, number, size and SHA-256, and starts the driver with the rights from the list | Reach the network |

The fetcher reads the data of strangers, so all it gets is the date, the time from the clock cell and random numbers. The part that gives rights checks the signatures itself and believes nobody.

**TLS 1.3 with [rustls](https://github.com/rustls/rustls),** cryptography from [RustCrypto](https://github.com/RustCrypto/rustls-rustcrypto) and the certificates that Mozilla trusts. All of it is Rust and builds for our cells without an operating system. Models in the cloud will use the same way later.

**In this order:** TLS first, then the signed list, then starting a fetched driver.

## Alternatives

- **An own server.** More control, but somebody has to pay for it, run it and protect it. The signature lets us move there at any time.
- **Everything on the stick.** All drivers together are half a megabyte today, so space is no reason to change. New drivers without writing the stick again are.
- **Trust GitHub and TLS alone.** Then one stolen password is enough to run code on every PC.
- **One key of the project for all drivers.** Simple, but one person would decide what everybody can install, and one stolen key would reach every PC.
- **A hardware key for every publisher.** Safer, because nobody can copy it. But it costs money, and a community must not begin with a bill.
- **A key in the cloud,** such as Azure Key Vault or the secrets of GitHub. Then an account decides again, and somebody pays or holds the key for the others.
- **Graviola or ring for the cryptography.** Both are faster and better tested. Graviola needs a processor from about 2014 on, and EvolOS wants to run on older ones. Ring needs a C compiler for every build.

## Consequences

- The provider from RustCrypto is young and calls itself not ready for production. TLS protects the way, the signature protects the PC. Before secrets such as keys for the cloud go through it, we decide again.
- Certificates need the date. The boot loader asks the firmware for it. If that date cannot be right, the time on which several time servers agree counts instead, see [ADR 0018](0018-time.md). If the clock of the PC is wrong in another way, EvolOS says so.
- TLS needs numbers nobody can guess. On a processor that offers none, EvolOS does not connect.
- Trusting a publisher is a big step as long as EvolOS does not limit what devices reach in memory. The question has to say so.
- A malicious program on the computer of a publisher can read the passphrase and use the key. For the list of the project, one such computer is not enough, because two people have to sign.
- A publisher who loses both keys starts again, and people have to agree again.
- Later, EvolOS itself could be the safe place: started from a stick on an old PC without a network, with a cell that signs and never gives the key away.
- The version of the interface between cells starts to matter, because parts are no longer built together.
- A fetched driver stays on the stick like the settings, see [ADR 0015](0015-save-on-the-stick.md), so that it works offline the next time.
