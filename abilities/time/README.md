# Time

Knows what time it is, everywhere in the world. [ADR 0018](../../docs/adr/0018-time.md) explains why it works this way.

| Folder | Content |
|---|---|
| [`clock/`](clock) | The cell `clock`. It finds out the time and tells it to connected programs |
| [`zones/`](zones) | A library: local time in 191 time zones, dates in English words, and when the sun rises and sets |

## Contract

The messages are in [`time.rs`](../../sdk/protocol/src/time.rs). A program that is connected to `Service::Time` gets `TimeEvent::Time` at once, if the time is known, and again whenever the clock learns something better. It says when the steady clock of all cells began, so nobody has to ask again for every second. With `TimeRequest::Check`, a program asks for a new look at the network. The chat and the fetcher are connected. The fetcher uses the time only if the clock of the PC cannot be right.

A program that shows the time passes it to `Zone::local` of `evolos-zones`. The user chooses a zone with `search`, and its IANA name such as `Europe/Berlin` is what to save. `find` reads it again. `Zone::sun` tells when the sun rises or sets in the city of the zone, on a day of its calendar. UTC has no city.

## Rights

The clock may know the date that the PC started with. It cannot open connections. The [network](../../services/network/src/times.rs) carries packets of 48 bytes between it and four time servers, on UDP port 123, and passes on one answer to each question, only from the address and port it asked. The library holds no rights.

## How it finds the time

1. It starts with the clock of the PC, which may be wrong.
2. As soon as the internet can be reached, it asks all four servers with [NTP](https://www.rfc-editor.org/rfc/rfc5905) in its simple form, [SNTP](https://www.rfc-editor.org/rfc/rfc4330).
3. It takes the time only if at least two servers, and more than half of those that answered, are within half a second of each other. Of these, it believes the one with the shortest way.
4. It asks again after about six hours. After a failure it waits one minute, then twice as long each time, up to six hours. Nothing makes it ask more than once a minute, except a restart of the cell.
5. Later corrections below half a second are not passed on, so the shown time does not jump.

An answer counts only if it repeats a random number from the question. The clock refuses servers that are not synchronized themselves and any time before this version of EvolOS was made. If a server says that it does not want to be asked, it is left alone until the next start.

## Time servers

Read on 24 December 2026:

| Server | Operator | What the operator says |
|---|---|---|
| `time.cloudflare.com` | Cloudflare | [Free for anyone](https://blog.cloudflare.com/secure-time/), as the source of time for all your devices. [Terms](https://developers.cloudflare.com/time-services/tos/) |
| `ptbtime1.ptb.de`, `ptbtime4.ptb.de` | PTB, the national metrology institute of Germany | [Public servers](https://time.ptb.de/files/Zeitserver_der_PTB_v1.0.pdf) at two sites |
| `ntp.se` | Netnod in Sweden | [Free to use for anyone anywhere](https://www.netnod.se/regular-page/swedish-distributed-time-service) |

We found no rule of theirs about products that use a server by default. Whoever distributes EvolOS to many people should ask them, or apply for [names of its own at the NTP Pool](https://www.ntppool.org/en/vendors.html).

Not used, for these reasons:

- **NTP Pool:** Its default names are not meant for products.
- **Google:** It spreads leap seconds over a day and [advises against mixing](https://developers.google.com/time/faq) its servers with others. Cloudflare [does not do this](https://developers.cloudflare.com/time-services/ntp/), and PTB sends UTC as it is.
- **NICT in Japan:** It [wants to be asked](https://jjy.nict.go.jp/tsp/PubNtp/qa.html) before a product uses its server by default.

## Limits

- NTP is not encrypted. Whoever controls the way into the internet can answer for all servers and lie.
- Two servers that tell the same wrong time win if at most one other server answers. Both servers of PTB have the same operator.
- The time is exact to about half of the way to the server and back, usually some hundredths of a second. Between two questions, the steady clock of the PC can drift.
- The random numbers come from the processor. If it offers none, they come from its cycle counter and can be guessed more easily.
- RFC 4330 recommends a random pause before the first question. The clock asks at once, because somebody is waiting for the time.
- During a leap second, the time can be off by one second.
- The zones are right from November 2026 to the end of 2037, as far as the rules are known today. They are not made for the past.
- Sunrise and sunset are those of one city for the whole zone, at sea level and without mountains. They are the minute that the US Naval Observatory says, for ten days in six cities between 2026 and 2037.
- Some small places with a time of their own have no zone in the list, for example Cambridge Bay in Canada or most stations in Antarctica.

## Tests

`python tools/check.py` runs them all.

- **Packets:** a real answer, answers to other questions, refusals, impossible times, the new count of seconds in 2036 and 200,000 damaged packets.
- **Clock:** servers that lie, disagree, repeat themselves, answer late or for another one, and the pauses between questions.
- **Zones:** the local time of all 191 zones for every hour from November 2026 to the end of 2037, compared with what Python calculates from the IANA database.
- **Sun:** 20 times from the US Naval Observatory, among them a sunset after midnight and one beyond the date line, and a sunrise and a sunset on each day of two years in every zone.
- **Whole system:** in QEMU, two of four [pretended servers](../../tests/qemu/fake_time.py) agree, one is an hour ahead and one is silent.

## Renew the zones

The table is from release 2026f of the [IANA time zone database](https://www.iana.org/time-zones). Countries change their rules, often with little notice. [`tools/zones.py`](../../tools/zones.py) writes the table and the data for its test again, and its first lines say how.
