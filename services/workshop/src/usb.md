- usb.endpoints() returns a list of { address, kind, size, interface }. The kind is "bulk" or "interrupt".
- usb.control(kind, request, value, index, last) sends a request to the device. All are numbers. If kind is 0x80 or more, last is the most bytes to read, and the result is a list of bytes, or null if it failed. Otherwise last is a list of bytes to send, and the result is true or false.
- usb.read(address, length, milliseconds) returns a list of bytes, or null if nothing came in time. The next call waits for the same transfer. For the kind "bulk", the length is a multiple of the size of the endpoint.
- usb.write(address, bytes) sends a list of bytes and returns true or false.

Limits: at most 4096 bytes for read and write, 512 bytes for a request that sends. Standard requests can only read, and the configuration is set already. Requests for new firmware are locked.
