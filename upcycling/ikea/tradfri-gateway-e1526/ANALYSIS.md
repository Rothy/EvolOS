# Analysis of the IKEA Trådfri gateway E1526

Claude Sonnet 5.6 wrote these notes in EvolOS on 2026-12-29, from photos of an opened device and from the web. **Nobody has checked the links or tried a step.** What counts as proven is in [device.toml](device.toml).

## Seen in the photos

- Half-round green board with the name `Polybus_5C` and the date code 1922. Micro USB at the straight edge, two buttons, three small lights.
- Metal module with the letters `Type1GC`, a chip with 8 pins, two square chips and a small black chip between the buttons.
- Network socket `ARJE-0034` on the other side, likely from Abracon.
- Contacts on the side of the network socket, without labels: two rows of 5 rectangular ones near the lower end, 7 round ones around them next to the name of the board, 6 or 7 round ones next to micro USB, and a few single ones in the middle. Which of them are for JTAG or a serial port is unknown. They could also belong to the Zigbee chip, and the socket may hide more.

## Main module

Murata Type 1GC with a Cypress CYW43907, now Infineon: Cortex-R4 with 320 MHz, Wi-Fi, network, USB and 2 MB of memory.

- [Overview of the module](https://www.murata.com/products/productdata/8813651361822/type1gc.pdf)
- Its contacts sit underneath. Among them are `JTAG_SEL` (B17), the input of the serial port (B18), `GPIO_4` to `GPIO_6` for JTAG, `GPIO_7` for the way it starts and `GPIO_8` as `TAP_SEL`: [data sheet of the module](https://www.mouser.com/datasheet/2/281/Murata_LBWA1UZ1GC_data_sheet_6478-1841409.pdf)
- It supports JTAG and SWD: [data sheet of the chip](https://www.mouser.com/datasheet/2/100/002-14829_CYW43907_WICED_IEEE_802.11_a_b_g_n_SoC_w-961633.pdf)
- The board of the manufacturer uses JTAG and a serial port with **3.3 V only**: [its guide](https://www.infineon.com/assets/row/public/documents/30/44/infineon-cyw943907aeval1f-evaluation-kit-user-guide-usermanual-en.pdf)
- [Not for new designs](https://www.infineon.com/part/CYW43907). The kit of the manufacturer, WICED, uses ThreadX or FreeRTOS.
- A search for the contacts of `Polybus` found nothing.

## What matters for EvolOS on it

- The chip can be locked. Then JTAG and USB are off, and it may only start signed software: [note of the manufacturer](https://www.infineon.com/assets/row/public/documents/30/42/infineon-an214842-cyw4390x-otp-programming-and-using-secure-boot-and-secure-flash-applicationnotes-en.pdf). Whether this one is locked is **unknown**. If it is, this way ends here. Never write to the memory for these settings, because that cannot be undone.
- The program runs from the flash outside of the module. A download over JTAG writes there by default: [forum of the manufacturer](https://community.infineon.com/t5/Wi-Fi-Combo/Programming-custom-PCBA-with-CYW43907/td-p/90390). So load the first tests only into memory.
- WICED uses OpenOCD with an adapter such as FT2232 or J-Link: [forum of the manufacturer](https://community.infineon.com/t5/Wi-Fi-Combo/BCM43907-Flashing-through-Uart-and-JTag-con-t/td-p/209182)

## Plan

1. Use an adapter with 3.3 V, for example with an FT2232H.
2. Copy the flash twice and compare both, before anything is written. This is the way back.
3. Find ground with a meter and without power. Then only listen on the serial port while the device starts. The [helper](../../../embedded/README.md#the-helper-for-old-devices) can do both, with power: the metal around the micro USB socket is likely the ground.
4. Look for JTAG, and find out whether the chip answers.
5. Load a first program into memory that switches a light and writes to the serial port.
6. Write the drivers: timer, serial port, flash, network and Wi-Fi. For Wi-Fi, check whether we may pass on what the manufacturer loads into the radio.

## Expected from the web

- 5 V and 1 A, no mains voltage inside. A Zigbee chip EFR32MG1P132, a network chip BCM5241 and the flash IS25CQ032: [diystuff.nl](https://diystuff.nl/tradfri/tradfri-gateway-teardown-coap-based-communication/)
- It opens with a twist of the top and three Phillips screws: [iFixit](https://www.ifixit.com/Teardown/Ikea+TR%C3%85DFRI+Gateway+Teardown/85936). iFixit suspects a chip of Apple for signing in.
- Somebody has [read the flash](https://blog.xynos.co.uk/2020/03/ikea-tradfri-gateway-extraction-and.html).

## Other ways

- **Keep it as it is,** and EvolOS uses it over the network. This needs the code on its label and an encrypted connection that EvolOS does not have yet. Never write the code down here.
- **An ESP32 in its case,** and the original board stays as it is.
