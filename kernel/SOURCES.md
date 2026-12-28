# Sources

For VT-d, the part of Intel processors that limits what devices reach. See [ADR 0060](../docs/adr/0060-devices-reach-only-their-memory.md).

| Short | Document |
| --- | --- |
| VT-d | [Intel Virtualization Technology for Directed I/O](https://cdrdv2-public.intel.com/919688/D51397-019-vt-directed-io-spec.pdf), revision 5.20, D51397-019 |
| PCI | [`pcireg.h`](https://github.com/freebsd/freebsd-src/blob/c8c08b82ca3124a25ff795c976d580f5e8659e42/sys/dev/pci/pcireg.h) of FreeBSD, as the PCI specification is not public |
| FreeBSD | [`intel_reg.h`](https://github.com/freebsd/freebsd-src/blob/c8c08b82ca3124a25ff795c976d580f5e8659e42/sys/x86/iommu/intel_reg.h) at commit `c8c08b82ca31`, BSD-2-Clause |
| ACPICA | [`actbl1.h`](https://github.com/acpica/acpica/blob/master/source/include/actbl1.h), the tables of the firmware |
| QEMU | [`intel_iommu_internal.h`](https://gitlab.com/qemu-project/qemu/-/blob/v11.0.0/hw/i386/intel_iommu_internal.h) of version 11.0.0, only to compare numbers |

The code was written from the specification and compared with FreeBSD. No code from Linux was used.

| In the code | Source | Checked against |
| --- | --- | --- |
| Table, units and memory of the firmware in `dmar.rs` | VT-d, 8.1, 8.3 and 8.4 | ACPICA `struct acpi_table_dmar` and the structures after it |
| Paths to devices in `dmar.rs` | VT-d, 8.3.1 | ACPICA `struct acpi_dmar_device_scope` |
| Bridges and the graphics unit in `boot/src/iommu.rs` | PCI | `services/manager/src/pci.rs` |
| Entries for buses and devices in `device_tables.rs` | VT-d, 9.1 and 9.3 | FreeBSD `DMAR_ROOT_R1_P`, `DMAR_CTX1_P`, `DMAR_CTX2_AW_*`, `DMAR_CTX2_DID` |
| Entries for memory in `device_tables.rs` | VT-d, 9.8 | FreeBSD `DMAR_PTE_R`, `DMAR_PTE_W` |
| `Abilities` in `vtd.rs` | VT-d, 11.4.2 and 11.4.3 | FreeBSD `DMAR_CAP_*`, `DMAR_ECAP_*`, QEMU |
| Commands in `vtd.rs` | VT-d, 6.5.2.1, 6.5.2.3, 6.5.2.8 and 6.5.2.9 | FreeBSD `DMAR_IQ_DESCR_*` |
| `Fault` in `vtd.rs` | VT-d, 7.1.3, 7.2.1 and 11.4.7.6 | FreeBSD `DMAR_FRCD2_*` |
| Registers and their bits in `boot/src/iommu.rs` | VT-d, 11.4.4 to 11.4.10 | FreeBSD `DMAR_GCMD_*`, `DMAR_FSTS_*`, `DMAR_PMEN_*`, `DMAR_IRTA_*` |
| `switch_on` in `boot/src/iommu.rs` | VT-d, 6.5.2 and 6.6 | |
| `written` in `boot/src/iommu.rs` | VT-d, 3.10 | |
| The empty table for interrupts | VT-d, 5.1.2.1 and 5.1.4 | |

FreeBSD reads two numbers with fewer bits than the specification gives them: how many domains there are and where the reports of faults begin. The code follows the specification.

## Different from FreeBSD on purpose

- **Every change makes the unit forget everything.** It is slower and leaves less room for mistakes.
- **The caches of the processor are always written back,** also where a unit looks into them.
- **Units with the old write buffers of 6.8 are not used.** The PC then stays without the limit.
- **A driver never gets the memory that the firmware names for its device.**
- **No interrupt for faults.** The kernel looks once a second.
