- network.card(address, hasCable) tells EvolOS about this network card: a list of the 6 bytes of its own address, and whether its cable has a connection. Call it in each round.
- network.receive(address, length) hands over a frame that arrived. It lies in memory from memory.take(), and the length is without the checksum at its end.
- network.next(address) writes the next frame to send into such memory, which needs room for 1514 bytes there. It returns the length, at least 60 bytes, or 0 if there is nothing to send. Call it only while the card has room for a frame.

During the try, nobody uses the card: network.next() returns 0, and what arrives goes nowhere. So write to the log what proves that the card works: its address, the cable, the first frame that arrives, and a frame that the card sends to itself if it can. Once the owner keeps the driver, EvolOS uses the card for its network and does everything above the frames.

The card receives frames to its own address, to all and to groups, not those to others. It adds the checksum when it sends. It changes nothing else in a frame, so leave out help with checksums, VLANs and joined packets. Its ring needs room for what arrives in 5 milliseconds.
