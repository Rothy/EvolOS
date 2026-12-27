# Sources

| Short | Document |
| --- | --- |
| FreeBSD | [`sys/dev/atkbdc`](https://github.com/freebsd/freebsd-src/tree/a7777f04b79ca27e08180bb89775c0d8e484cfa1/sys/dev/atkbdc) and `sys/sys/mouse.h` at commit `a7777f04b79c`, BSD licenses |
| IBM | [Personal System/2 Hardware Interface Technical Reference](https://archive.org/details/bitsavers_ibmpcps2PereInterfaceTechnicalReferenceMay88_20785559), May 1988, section "Keyboard and Auxiliary Device Controller (Type 1)" |
| Microsoft | [USB HID to PS/2 Scan Code Translation Table](https://download.microsoft.com/download/1/6/1/161ba512-40e2-4cc9-843a-923143f3456c/translate.pdf) |
| Chapweske | [The PS/2 Mouse Interface](https://isdaman.com/alsos/hardware/mouse/ps2interface.htm), Adam Chapweske, 2001 |

No code from Linux was used. The names are those of `src` and `program.js`.

| In the code | Source | Checked against |
| --- | --- | --- |
| Status bits, commands for the controller, settings | FreeBSD `atkbdcreg.h` | IBM, pages 7 to 11 |
| Commands for the keyboard, `ACKNOWLEDGED` | FreeBSD `atkbdcreg.h`, `atkbd.c` | IBM, keyboard |
| Commands for the mouse | FreeBSD `atkbdcreg.h`, `psm.c` | Chapweske |
| Rates that switch the wheel on, `HAS_WHEEL` | FreeBSD `enable_msintelli` in `psm.c` | Chapweske |
| Bytes of a movement | FreeBSD `mouse.h` | Chapweske |
| `KEYS`, `EXTENDED` | Microsoft, all 103 entries | |
| Commands that the [driver cell](../../../services/driver) locks | IBM: A4 to A6 are for a password, D1 and F0 to FF can restart the PC | |
