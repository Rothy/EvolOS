# ADR 0009: WebAssembly runs in a cell for each program

- **Status:** Proposed, NOT APPROVED
- **Date:** 2026-12-23

## Context

The [plan](../plan.md#42-cell-model) names WebAssembly as the default for abilities and apps. [ADR 0002](0002-own-kernel-and-cells.md) postponed it until strangers write abilities. Which runtime we use, and how it fits cells that cannot create executable code, is open.

## Proposal

1. Port an existing runtime and write none. Wasmtime with its interpreter is tried first, WAMR is the comparison.
2. Every program gets its own runtime cell. It can only import what its cell holds handles for.
3. Start with an interpreter. Speed comes from a separate translator cell whose result is started as a program. Translating while running stays out.

Comparison, dependencies, risks and milestones are in the [proposal](../architecture/wasm-runtime-proposal.md).

## Consequences

- The protection "no cell creates executable code" stays.
- First abilities are slower than native ones, and each cell carries a runtime.
- We depend on a port that has to follow its project.
