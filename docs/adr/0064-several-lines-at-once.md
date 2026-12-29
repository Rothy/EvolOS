# ADR 0064: Several lines into the network work at the same time

- **Status:** Accepted, provisional
- **Date:** 2026-12-29

## Context

A PC can have two network cards, and one day a cable and Wi-Fi. Until now, EvolOS started the drivers of all cards, but the network used only the card whose driver had answered last. The others stayed silent. If a driver started again, the network moved to its card and all connections ended. Of several cards with the same driver, only the first one was used.

Other systems switch from one line to the other when a cable is plugged in, and back when it is pulled out. The maintainer wants something else: both lines stay active, the faster one is preferred, and there is never a loop.

## Decision

**Each card is a line of its own.** A line has its own address, router, name server, neighbours and check of the way into the internet. All lines work at the same time, at most four.

**A new connection takes the best line that leads there:**

1. A line whose own network contains the target. If several do, the preferred one.
2. For everything else, a line that has reached the internet.
3. Then the faster one. The driver tells the speed.
4. Then the lower hardware address, so that the order is always the same.

If a connection cannot be opened there, it tries the next line that may lead there.

**An open connection stays on its line.** If the line loses its cable or its address, its connections end at once, and whoever needs one opens it again on another line. If a connection into the internet fails while the cable is still in, the line is checked, and new connections use another one until the check succeeds.

**Nothing jumps back and forth.** A line that failed has to work for 10 seconds before it is preferred again. Each further failure doubles this, up to 5 minutes, and 10 minutes without one make up for all of them. A line that works as well as the preferred one replaces it only if it is at least twice as fast.

**There is no loop, because nothing is passed on.** EvolOS is a computer with two lines and not a switch or a router:

- What arrives on a line is read there and never sent on to another one.
- A line answers questions about addresses (ARP, neighbours in IPv6) only for its own, also if both are in the same network.
- An answer leaves over the line where the question came in.
- What a unit says about itself (mDNS) goes out once on each line. What others say is not repeated.

**A fixed address belongs to one card.** Two cards with the same address would disturb each other. EvolOS takes the card in whose network the address is, or else one that got no address, or else the preferred one. The number of the card is saved with the address. The other cards keep their automatic addresses.

**Setup shows each line** with its state, and which one is preferred. There is no switch for it.

## Alternatives

- **One line at a time,** as before. Simple, but every change ends all connections, and a server that is only on the second line is out of reach.
- **Join the lines to a faster one** (bonding). The switch at the other end has to take part, and it does not work with a cable and Wi-Fi.
- **Connect the lines** (bridge). With both in the same network this is exactly the loop that brings a network down.
- **Move open connections to the other line.** TCP is bound to its address. MPTCP and QUIC can do it, but the servers have to take part.
- **Measure the speed.** It would cost traffic and time, and the result changes all the time.

## Consequences

- A person can plug in and pull out cables while EvolOS runs, and new connections find their way.
- **A line that fails silently costs time.** The first connection into the internet waits 6 to 10 seconds before it tries the other line.
- **A name can be asked again on the other line.** If a name server at home blocks some names, a second line with another one gets around it.
- **The same private address can mean two computers** if two routers use the same range. EvolOS uses the line where it found the server. After a restart it does not know that any more and takes the preferred one. Two such servers appear once in the list.
- On a PC without the card that a fixed address was saved for, all cards get automatic addresses.
- If one card of a driver stops, the driver starts again, and all its cards lose their connections.
- Drivers and network speak version 7 of the [protocol](../../sdk/protocol/src/lib.rs). A driver now serves all its cards and tells their speed.

## Open

- **Wi-Fi is one more line.** Its driver has to send whole Ethernet frames, and its card has to say that it is wireless. As its speed, it should tell what it really reaches, in coarse steps, because the rate on the box is much too high and the real one changes every second.
- Nobody has tried two cards on a real PC. The tests use two virtual ones.
- Whether a person wants to choose the preferred line, for example because one costs money for each gigabyte.
