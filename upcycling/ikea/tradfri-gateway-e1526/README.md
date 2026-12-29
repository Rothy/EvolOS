# IKEA Trådfri gateway E1526

Connects lamps and switches that speak Zigbee with the home network. The goal is a gateway between Zigbee and EvolOS.

**Today:** the chips are known from photos of an opened device. Nobody has tried anything on it.

## What is inside

A round board with two computers: a module with Wi-Fi that runs the gateway, and a radio chip for Zigbee. It has a network socket, two buttons and three lights, and gets 5 V over micro USB. The back has a field with 10 flat contacts and some round ones. What they lead to is not known.

## What is possible

| Way | What speaks for it | What is open |
|---|---|---|
| **EvolOS Embedded on the main module** | A Cortex-R4 with 320 MHz, 2 MB of memory, flash, network and Wi-Fi. The manufacturer describes it in a public data sheet | EvolOS has no start and no drivers for this chip. Whether it starts software of others |
| **An ESP32 with EvolOS Embedded takes the place of the main module** and uses the Zigbee chip | The same kind of Zigbee chip already works as the center of a network with other firmware, on a module of IKEA | Here, the chip is on the board and not on that module, so its contacts have to be found. Whether we may pass on that firmware |
| **Connect** | It can be used in the home network, without a cloud | It gets no more updates, according to the project pytradfri |

## Next

Find out where the contacts on the back lead, with a meter and without power. Unplug it before you open it. After that, the [helper](../../../embedded/README.md#the-helper-for-old-devices) can measure the contacts and listen. The [analysis](ANALYSIS.md) has a plan and what an AI found about the chips.
