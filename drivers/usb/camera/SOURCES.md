# Sources

| Short | Document |
| --- | --- |
| UVC | [USB Device Class Definition for Video Devices](https://www.usb.org/sites/default/files/USB_Video_Class_1_5.zip), revision 1.5. The lengths of 1.0 and 1.1 are in its table 4-75 |
| Uncompressed | Uncompressed Payload, revision 1.5, in the same archive |
| MJPEG | Motion-JPEG Payload, revision 1.5, in the same archive |
| USB 2 | [Universal Serial Bus Specification](https://www.usb.org/document-library/usb-20-specification), revision 2.0 |
| OpenBSD | [`uvideo.h`](https://github.com/openbsd/src/blob/master/sys/dev/usb/uvideo.h) 1.72 and [`uvideo.c`](https://github.com/openbsd/src/blob/master/sys/dev/usb/uvideo.c), ISC. Only compared, no code was taken |

No code from Linux was used.

| In the code | Source | Checked against |
| --- | --- | --- |
| Class and kinds of descriptors in `descriptor.rs` | UVC, A.1 to A.6 | OpenBSD `uvideo.h` |
| Version of the camera, endpoint of the pictures | UVC, 3.7.2 and 3.9.2.1 | OpenBSD `uvideo.h` |
| Formats and sizes, YUY2 and NV12 | Uncompressed, 3.1 | OpenBSD `uvideo.h`, `uvideo.c` |
| Sizes for JPEG | MJPEG, 3.1 | OpenBSD `uvideo.h` |
| Settings and endpoints, several packets at once | UVC, 3.10. USB 2, 9.6.6 | OpenBSD `uvideo.c` |
| Requests, proposal and agreement in `standard.rs` | UVC, 4.3.1.1, table 4-75, A.8 and A.9.8 | OpenBSD `uvideo.h`, `uvideo.c` |
| Head of a payload | UVC, 2.4.3.3, table 2-5 | OpenBSD `uvideo.h` |
| End of a payload of a bulk endpoint in `camera.rs` | UVC, 2.4.3.2.1 | OpenBSD `uvideo.c` |

## Tested

No real camera has been reported yet. In QEMU, the driver shows the pictures of [`fake_camera.py`](../../../tests/qemu/fake_camera.py), once from an isochronous and once from a bulk endpoint. EvolOS made it itself, so it can share a mistake with this driver.
