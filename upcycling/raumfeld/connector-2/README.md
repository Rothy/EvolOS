# Raumfeld Connector 2

A music player for the network, without a speaker of its own. It has a line input, a line output and an optical output. The goal is EvolOS Embedded on it, first as a device for sound.

**Today:** a file for a USB stick starts EvolOS Embedded in its memory and lets the two lights take turns. Tested only in QEMU, **not yet on a real device**.

## Try it

You need a USB stick with FAT32. The device stays closed.

1. Build the file with `python tools/connector2.py`. Copy `connect2.img` onto the stick, not into a folder.
2. Unplug the Connector 2 and plug in the stick.
3. Hold **Reset**, plug in the power, and keep holding for about 10 seconds.
4. Wait up to a minute and watch the two lights.

| Lights | Meaning |
|---|---|
| They take turns, each about a second | EvolOS Embedded runs |
| Both blink together, fast | It started and then failed |
| Anything else | It did not start |

To end it, unplug the power, remove the stick and plug the power in again. The software of the manufacturer should start as before.

**What it changes:** our program writes only to the memory that is empty after switching off. The bootloader itself probably saves its own settings when Reset is held. We cannot change that.

**If the device does not start as before,** the manufacturer has a [guide and a file](https://support.teufel.de/hc/en-us/articles/360001499849-Teufel-Raumfeld-devices-reinstalling-the-firmware) to install its software again. This removes your settings.

## Next

1. A report from a real device
2. Network over the cable, and pairing with EvolOS
3. Sound: playing, then recording
4. Installing, only after the way back was tried
5. Wi-Fi. Its chip probably needs firmware of the manufacturer, and the license has to be checked first
