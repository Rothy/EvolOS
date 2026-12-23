# ADR 0011: Existing software runs through optional runtimes

- **Status:** Proposed, NOT APPROVED
- **Date:** 2026-12-23

## Context

People will want to bring programs along that were not made for EvolOS. A guest system in a virtual machine would be the shortest way, but EvolOS would then only be a frame around Linux or Windows.

## Proposal

1. Each kind of software gets a runtime outside the kernel: recompiled programs first, then Java, Linux and Windows programs. A hypervisor is not a priority.
2. A runtime is an ordinary package. It has no special rights, and neither have the programs in it.
3. Packages name the runtime they need. The package manager finds it in the stores the user trusts.
4. The kernel gets no call that only serves one of these layers.

Order, examples, dependencies, risks and milestones are in the [proposal](../architecture/application-compatibility.md).

## Consequences

- Not every program will run, and we say so.
- Every layer is a project of its own and needs its own maintainers.
- [ADR 0002](0002-own-kernel-and-cells.md) stays valid: no POSIX in the kernel.
