
If the device is a camera, the program only prepares it, switches it on and off, and describes its packets. EvolOS collects the packets, puts the pictures together and shows them to the owner, who opens them with the button "Open camera". The packets never reach the program, so do not read them with usb.read().

- camera.modes(list) tells EvolOS that this is a camera. Call it once in start(), with 1 to 64 objects { width, height, format, rate }. The format is "yuy2", "nv12" or "jpeg", and rate is the number of pictures in a second. The camera has to send one of these formats by itself.

A camera has these functions. It needs no round().
- begin(mode) is called when somebody looks. mode is the place in the list. Prepare the camera for it with usb.control() and return the object below, or false if the camera refuses. It has 10 seconds, like the next two.
- go(mode) may be missing. It is called as soon as packets can arrive, for a camera that has to be started only then.
- end() is called when nobody looks any more. Switch the camera off. It stays off outside of begin() and end().

The object that begin() returns says where the packets come from and how a picture is made of them. Leave out what does not apply:
- interface, setting, endpoint: numbers. EvolOS selects this setting. Without them it takes the endpoint with the largest packets, and it writes all possible ones to the log.
- payload: only for an endpoint of the kind bulk, the most bytes that the camera sends in one go. Without it, a short packet ends them. What comes in one go counts as one packet here.
- head: how many bytes in front of the content of each packet are no picture, or { byte: 0 } if the byte at this place says it.
- first, last: how to recognize the packet that begins or ends a picture, as { byte: 1, mask: 2 } if one of these bits is set in the byte at this place, or as { byte: 0, bytes: [0xFF, 0xD8] } if these bytes are there. Add head to it if only this packet has another head.
- turn: { byte, mask } if these bits change with each new picture.
- error: a mark like first, for a packet that spoils its picture.
- before: a list of bytes that belong in front of each picture, such as the head of a JPEG file that the camera leaves out.

At least one of first, last and turn is needed, except for "jpeg", where each picture begins with the bytes FF D8 of a file.

During the try, EvolOS switches the camera on in its first mode for a moment. The log then says which packets came, how they begin and how long the pictures were. Correct the description of the packets from that.
