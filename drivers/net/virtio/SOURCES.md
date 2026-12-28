# Sources

[Virtual I/O Device (VIRTIO) Version 1.4](https://docs.oasis-open.org/virtio/virtio/v1.4/cs01/virtio-v1.4-cs01.html), Committee Specification 01, OASIS.

| In the code | Section |
| --- | --- |
| Status bits in `card.rs` | 2.1 Device Status Field |
| Start sequence in `Card::start` | 3.1.1 Driver Requirements: Device Initialization, 5.1.5 Device Initialization |
| Offsets in `mod common` | 4.1.4.3 Common configuration structure layout |
| Address of the notification | 4.1.4.4 Notification structure layout |
| Features | 5.1.3 Feature bits, 6 Reserved Feature Bits |
| Hardware address, cable and speed | 5.1.4 Device configuration layout |
| Rings in `queue.rs` | 2.7 Split Virtqueues |
| Header and size of the buffers | 5.1.9 Device Operation |
| Finding the structures, in the [manager](../../../services/manager/src/pci.rs) | 4.1.2 PCI Device Discovery, 4.1.4 Virtio Structure PCI Capabilities |

No code of another driver was used.
