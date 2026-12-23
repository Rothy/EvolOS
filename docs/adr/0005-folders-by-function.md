# ADR 0005: Folders follow function, device ids are data

- **Status:** Accepted, provisional
- **Date:** 2026-12-23

## Context

Many people and their AIs should be able to work at the same time without getting in each other's way. Until now, everything that runs in a cell was in one folder, `cells/`.

For drivers, the first idea was one folder per vendor and, inside it, one per device id, because that is how a computer recognizes its hardware. It does not hold up:

- One driver serves many ids. In Linux, [e1000e](https://github.com/torvalds/linux/blob/master/drivers/net/ethernet/intel/e1000e/netdev.c) lists 113 device ids and [r8169](https://github.com/torvalds/linux/blob/master/drivers/net/ethernet/realtek/r8169_main.c) the ids of seven vendors.
- Many drivers need no vendor at all. Our USB driver serves every controller of the class xHCI, no matter who built it.
- Some devices have no vendor id, for example PS/2 keyboards and most parts of a Raspberry Pi.

[Fuchsia](https://fuchsia.dev/fuchsia-src/contribute/governance/rfcs/0287_config_with_dml), [Redox](https://gitlab.redox-os.org/redox-os/base/-/raw/main/drivers/net/e1000d/config.toml) and [sDDF for seL4](https://github.com/au-ts/sddf/blob/main/docs/drivers.md) sort by function and keep the ids in a file next to the driver.

## Decision

- The top folders say what a part is for. [CONTRIBUTING.md](../../CONTRIBUTING.md#where-things-go) lists them.
- A driver lives in `drivers/<function>/<driver or chip family>/`.
- Each driver gets a manifest with the devices it matches. An index from id to driver is generated from all manifests. It gives the view by vendor and device without a second place to maintain.
- More exact matches win: subsystem, then vendor and device, then class. If two drivers claim the same device equally, the check fails.
- A manifest asks for rights, it never grants them. The manager gives a driver only the device that matched.
- Folder names have no meaning while EvolOS runs.

## Consequences

- The folders exist. The manifest, the index and the choice of a driver by id follow with the second driver for a PCI device. Until then, the [manager](../../services/manager/src/manifest.rs) connects every cell by name.
- The USB driver still contains keyboards, mice and hubs. A driver for another kind of USB device first needs an interface between it and the controller.
- Drivers by people we do not know need the IOMMU first. Without it, a driver for a device that writes into memory could reach everything, see [known limits](../architecture.md#known-limits).
