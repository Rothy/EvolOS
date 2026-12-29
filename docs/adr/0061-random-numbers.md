# ADR 0061: Without RDRAND, the firmware may give the random numbers

- **Status:** Accepted by the maintainer on 2026-12-28, for [#1](https://github.com/Rothy/EvolOS/issues/1)
- **Date:** 2026-12-28

## Context

Every encrypted connection and every key begins with numbers that nobody can guess. EvolOS takes them from the instruction RDRAND. Intel processors have it since Ivy Bridge (2012). AMD processors from before Zen have none or one that is known to fail. On those PCs, EvolOS refuses encrypted connections and pairing, see [issue 1](https://github.com/Rothy/EvolOS/issues/1).

Numbers that only look random are worse than none, because nobody notices. So a source counts only if there is a reason to believe in it.

### What the sources are worth

| Source | What is known | Counts |
|---|---|---|
| **RDRAND** of Intel, and of AMD since Zen | Made for this purpose. Fails visibly, apart from known errors that a check at the start finds | Yes, as before |
| **RDRAND of AMD before Zen** | Linux [hides it](https://lore.kernel.org/linux-doc/1566809975147242@kroah.com/) on the families 15h and 16h, because it can give the same value again and again after sleep. A [report of 2026](https://ratatoskr.run/b4-sent/2026/04/3534834) names one that always gives zeros | No |
| **Firmware**, `EFI_RNG_PROTOCOL` | Made for this purpose. The algorithm RAW gives [entropy directly from the source](https://learn.microsoft.com/windows-hardware/drivers/bringup/uefi-entropy-gathering-protocol), and a generator behind the protocol needs a strength of at least 256 bits. Linux takes its first seed from there | Yes, with the rules below |
| **Differences in timing** (jitter) | The C library [jitterentropy](https://www.chronox.de/jent/CPU-Jitter-NPTRNG.pdf) is well examined. The Rust version `rand_jitter` says itself that it is not for cryptography | Not now |
| **A seed saved on the stick** | Whoever copies the stick has it too, and both copies would continue with the same numbers | No, and none is saved |
| **Clock, addresses, serial numbers** | Can be guessed | No |

The standard for such sources is [NIST SP 800-90B](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/nist.sp.800-90b.pdf). It wants a million raw values of each source and an examination of how it works. EvolOS cannot do that on a PC that it has never seen. Tests while it runs only find a source that has failed. **They never prove that a source is good.**

## Decision

1. **A trusted RDRAND stays the only source where it exists.** Nothing changes for these PCs. The firmware is not even asked.
2. **The firmware counts only if the processor has no RDRAND at all.** If there is one that EvolOS does not trust, the firmware may pass on exactly those numbers: [the usual implementation](https://github.com/tianocore/edk2/tree/master/SecurityPkg/RandomNumberGenerator/RngDxe) on x86 takes them from RDRAND. EvolOS cannot tell, so it refuses.
3. **Only named algorithms count:** RAW first, then the generators of SP 800-90 with 256 bits. An unnamed default or an outdated algorithm does not.
4. **EvolOS asks four times for 32 bytes, anew at each start.** If any 8 bytes come twice, the source has failed, and EvolOS refuses.
5. **In every other case EvolOS refuses as before,** and says so.

### From the firmware to a connection

- The boot loader asks before it takes over the PC, and gives the answer only to the manager. It never reaches the log.
- The manager turns the 128 bytes into a key with SHA-256 and gives it to the generator ChaCha20. Both come from RustCrypto. SHA-256 is one of the functions that SP 800-90B accepts for this. A number that does not count, from the processor or its clock, goes in as well. It cannot do harm.
- The cells `fetcher`, `web` and `devices` get a seed of their own at each start, with the right **get random numbers**. From one seed, nobody can calculate another.
- In the cell, ChaCha20 makes the numbers from the seed. The kernel knows nothing of all this.

## Alternatives

- **Trust the firmware on every PC, and mix it with RDRAND.** Linux and Windows mix all they have. Here it would add a source on PCs that have a good one, and ask firmware that nobody has tried. It can follow if there is a reason.
- **Refuse as before.** Safest, but PCs with a good source would stay without the internet.
- **jitterentropy in C.** It would help most of the PCs that are still refused. EvolOS would need a C compiler, and somebody has to judge the timing of old processors.
- **Let a person type or move the mouse.** Nobody can say how much that is worth, and each start would need a person.

## Consequences

- An old PC with such firmware can load files, ask models on the internet and pair devices.
- **Many old PCs are still refused.** The protocol is [part of UEFI since 2.4](https://github.com/tianocore/edk2/blob/master/MdePkg/Include/Protocol/Rng.h) of 2013, and it is optional. Most PCs from before 2012 are older than that. How many have it is not known.
- Whoever trusts the firmware here trusts the maker of the PC. The same firmware starts EvolOS and could change anything, so this adds nobody new. But a maker can have made a mistake that no check finds.
- If a virtual machine continues from a saved state, its cells repeat their numbers. This only concerns machines without RDRAND.
- Whoever takes over a cell can calculate its earlier numbers since its start, because the generator does not forget its key.

## Open

- Whether jitterentropy is worth the C compiler. Until somebody shows that it is, it stays out.
- Tested only in QEMU. No real PC without RDRAND has tried it.
