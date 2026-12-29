# Sources

| Short | Document |
| --- | --- |
| xHCI | [eXtensible Host Controller Interface for Universal Serial Bus](https://www.intel.com/content/dam/www/public/us/en/documents/technical-specifications/extensible-host-controler-interface-usb-xhci.pdf), revision 1.2 |
| USB 2 | [Universal Serial Bus Specification](https://www.usb.org/document-library/usb-20-specification), revision 2.0 |
| USB 3 | [Universal Serial Bus 3.2 Specification](https://www.usb.org/document-library/usb-32-revision-11-june-2022) |
| HID | [Device Class Definition for Human Interface Devices](https://www.usb.org/document-library/device-class-definition-hid-111), version 1.11 |
| Bulk-Only | [Universal Serial Bus Mass Storage Class, Bulk-Only Transport](https://www.usb.org/document-library/mass-storage-bulk-only-10), revision 1.0 |
| SCSI | SCSI Primary Commands (SPC-4) and SCSI Block Commands (SBC-3) of [T10](https://www.t10.org/) |
| CDC | [Class definitions for communication devices](https://www.usb.org/document-library/class-definitions-communication-devices-12), version 1.2, with the part for PSTN devices |
| Android | [usb-serial-for-android](https://github.com/mik3y/usb-serial-for-android), MIT. Only compared, no code was taken |
| FreeBSD | [`sys`](https://github.com/freebsd/freebsd-src/tree/5fafd63b475cfd8a3558e7e403ad0ac0fbfec236/sys) at commit `5fafd63b475c`, BSD-2-Clause. Only compared, no code was taken |
| OpenBSD | [`uvideo.c`](https://github.com/openbsd/src/blob/master/sys/dev/usb/uvideo.c), ISC. Only compared, no code was taken |

No code from Linux was used.

| In the code | Source | Checked against |
| --- | --- | --- |
| Offsets and bits of the registers in `controller.rs` | xHCI, 5.3 to 5.6 | FreeBSD `xhcireg.h` |
| Types and results of the entries in a ring | xHCI, 6.4.5 and 6.4.6 | FreeBSD `xhci.h` |
| Size and place of the data of a disk | xHCI, 6.4.1 | FreeBSD `xhci.h`, `XHCI_TD_PAYLOAD_MAX` |
| `take_over` | xHCI, 7.1 and 7.2 | FreeBSD `xhcireg.h` |
| Lists for slots and endpoints, `interval` | xHCI, 6.2 | |
| End of a stream from a bulk endpoint in `stream.rs` | xHCI, 4.6.8. USB 2, 9.4.1 and 9.4.5 | OpenBSD `uvideo.c`, `uvideo_vs_close` |
| Isochronous endpoints and transfers in `context.rs` and `stream.rs` | xHCI, 4.10.3, 4.11.2.3, 4.14.2, 5.3.9, 6.2.3 and 6.4.1.3 | FreeBSD `xhci.c`, `xhci_setup_isoc` |
| Endpoints with several packets at once, `Flow` | USB 2, 9.6.6. USB 3, 9.6.7 | FreeBSD `usb.h` |
| Reset and warm reset of a port | xHCI, 4.19.5 and 5.4.8 | FreeBSD `xhcireg.h` |
| Requests to devices and hubs | USB 2, 9.4 and 11.24 | FreeBSD `usb.h` |
| `descriptor.rs` | USB 2, 9.6. USB 3, 9.6.7. Bulk-Only, 4.3 | FreeBSD `usb.h` |
| `hid.rs` | HID, 5 to 7 | |
| Wrapper and status in `storage.rs` | Bulk-Only, 5.1 and 5.2 | FreeBSD `umass.c` |
| `serial.rs`, the standard | CDC, PSTN 6.3 | Android `CdcAcmSerialDriver` |
| `serial.rs`, CP210x | FreeBSD `uslcom.c` | Android `Cp21xxSerialDriver` |
| `serial.rs`, FTDI | FreeBSD `uftdi.c`, `uftdi_reg.h` | Android `FtdiSerialDriver`. Tried with the FTDI chip of QEMU |
| `serial.rs`, CH340 | Android `Ch34xSerialDriver` | FreeBSD `uchcom.c`, only the names of the registers and the lines |
| Commands and troubles in `storage.rs` | SCSI | FreeBSD `scsi_all.h` |
