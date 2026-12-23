# ADR 0001: Version 0.1 uses the UEFI firmware for input and output

- **Status:** Replaced by [ADR 0002](0002-own-kernel-and-cells.md)
- **Date:** 2026-12-23

## Context

The first work package should boot to the `ai>` prompt on real PCs. Without the firmware, USB keyboards need our own xHCI and HID drivers. Without those drivers, many PCs would accept no input at all.

## Decision

Version 0.1 is a UEFI program and does not call `ExitBootServices` yet. Screen, keyboard and shutdown go through the firmware.

## Consequences

- The boot path can be tested early on many PCs.
- There is **no kernel of our own yet**, and there are no cells and no isolation. Phase 1 is therefore not complete.
- Our own kernel will take over later, after `ExitBootServices`. Until then, we build no services that depend directly on UEFI.
