# A helper to look into old devices

> Search: generalhelfer, helper old devices, measure contacts, measure voltage, listen serial port, usb serial adapter, find baud rate, kontakte messen, spannung messen, serielle schnittstelle abhören

A helper is an ESP32-C3 that measures up to 13 V with two resistors, and listens to a serial port of up to 3.3 V. It never sends. EvolOS makes it for you: write `upcycle` with the name of your device. When the AI wants to measure, plug a board into USB and select **Make it my helper**. This replaces what is on the board. Then touch the contact that EvolOS names, and the AI reads the value. Never use it on a device with mains voltage inside.
