What a driver in EvolOS can do today:
- It talks to one USB device with control requests, and with endpoints of the kinds bulk and interrupt.
- It shows what it finds out as lines of text on the page of the driver. The owner of the device reads them there.

What it cannot do yet:
- Isochronous endpoints. Most webcams, microphones, speakers and headsets send their picture and sound through them.
- Give other programs a camera, sound, Bluetooth, a network, a disk, a printer or keys. There is only the text on the page.
- Bring a file with firmware that the device needs after each start.
