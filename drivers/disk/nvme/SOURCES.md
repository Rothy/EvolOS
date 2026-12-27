# Sources

| Short | Document |
| --- | --- |
| Base | [NVM Express Base Specification](https://nvmexpress.org/wp-content/uploads/NVM-Express-Base-Specification-Revision-2.4-Ratified-2026.07.31.pdf), revision 2.4 |
| PCIe | [NVMe over PCIe Transport Specification](https://nvmexpress.org/wp-content/uploads/NVM-Express-NVMe-over-PCIe-Transport-Specification-Revision-1.4-Ratified-2026.07.31.pdf), revision 1.4 |
| NVM | [NVM Command Set Specification](https://nvmexpress.org/wp-content/uploads/NVM-Express-NVM-Command-Set-Specification-Revision-1.3-Ratified-2026.07.31.pdf), revision 1.3 |
| FreeBSD | [`sys/dev/nvme`](https://github.com/freebsd/freebsd-src/tree/c8c08b82ca3124a25ff795c976d580f5e8659e42/sys/dev/nvme) at commit `c8c08b82ca31`, BSD-2-Clause |

The driver was written from the specifications and compared with FreeBSD. No code from Linux was used.

| In the code | Source | Checked against |
| --- | --- | --- |
| Class in `driver.toml` | FreeBSD `pcireg.h`, `nvme_pci.c`. PCIe, 3.8.1.5 only names the document with the numbers | |
| `CAP`, `CC`, `CSTS`, `AQA`, `ASQ`, `ACQ` in `registers.rs` | Base, 3.1.4 | FreeBSD `nvme.h` |
| Doorbells in `registers.rs` and `queue.rs` | PCIe, 3.1.2.1 and the section after it | FreeBSD `nvme.h`, `nvme_qpair.c` |
| Command in `queue.rs` | Base, Common Command Format | FreeBSD `struct nvme_command` |
| Answer, its status and its phase in `queue.rs` | Base, 4.2.1, 4.2.3 and 4.2.4 | FreeBSD `struct nvme_completion`, `nvme_qpair_process_completions` |
| `reset` in `controller.rs` | Base, 3.5.1 | FreeBSD `nvme_ctrlr_disable`, `nvme_ctrlr_enable` |
| `identify` in `controller.rs` | Base, 5.2.14 | FreeBSD `struct nvme_controller_data` |
| `disk` in `controller.rs` | NVM, Identify Namespace | FreeBSD `struct nvme_namespace_data` |
| `set_up` in `controller.rs` | Base, 5.2.30.1.5 and the commands that create queues | FreeBSD `nvme_ctrlr_cmd.c` |
| `read` and `read_row` in `controller.rs` | NVM, 3.3.4 | FreeBSD `nvme_ns_rw_cmd` |
| `write_row` in `controller.rs` | NVM, 3.3.6 | FreeBSD `nvme_ns_write_cmd` |
| `flush` in `controller.rs` | Base, 7.2 | FreeBSD `nvme_ns_flush_cmd` |
| `announce_power_off` and `wait_for_rest` in `controller.rs` | Base, 3.6.1 | FreeBSD `nvme_ctrlr_shutdown`, `enum nvme_admin_opcode` |

## Commands it sends

Identify, Set Features for the number of queues, Create I/O Completion Queue, Create I/O Submission Queue and Read. Before the power goes, it also sends Delete I/O Submission Queue and Delete I/O Completion Queue, which only remove the two queues in the memory of the PC. Only to a disk that the manager opened, it also sends Write and Flush. Tests make sure that there are no others and that no other disk gets these two. When a disk is opened: [ADR 0047](../../../docs/adr/0047-install-on-a-disk.md).

## Numbers in an error message

If a controller does not start, its message in the list of the hardware ends with two numbers in brackets: `CC` and `CSTS`. Please include them in a [report](../../../CONTRIBUTING.md#ideas-and-questions).

## Different from FreeBSD on purpose

- **One command at a time, for one page of memory.** It is slower and leaves less room for mistakes.
- **No interrupts.** The driver looks for the answer itself.
- **The same limit for every disk when the power goes.** FreeBSD uses the time that the disk names, this driver waits up to eight seconds.
- **No extra wait after a reset** for the few older models that FreeBSD lists.
- **Not used:** disks with extra bytes for each block, and the serial number.
