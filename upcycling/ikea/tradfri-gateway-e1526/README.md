# IKEA Trådfri gateway E1526

Connects lamps and switches that speak Zigbee with the home network. The goal is a gateway between Zigbee and EvolOS.

**Today:** only an analysis of a public photo. Nobody has tried anything on a device.

## What is possible

| Way | What speaks for it | What is open |
|---|---|---|
| **An ESP32 with EvolOS Embedded takes the place of the main chip** and uses the Zigbee chip | The same kind of Zigbee chip already works as the center of a network with other firmware, on a module of IKEA | Here, the chip is on the board and not on that module, so its contacts have to be found. Whether we may pass on that firmware |
| **EvolOS Embedded on the main chip** | It has network and Wi-Fi already | We found no free firmware for it, and we do not know whether it starts software of others |
| **Connect** | It can be used in the home network, without a cloud | It gets no more updates, according to the project pytradfri |

## Next

Photos of both sides, sharp enough to read the chips. It gets 5 V from a USB power supply. Unplug it before you open it.
