# Upcycling

A second life for old devices. Each folder says what is inside a device, what is possible with it, and what somebody has really tried. How we decide: [ADR 0068](../docs/adr/0068-upcycling.md).

**Never open a device with mains voltage inside.** We only work on devices that get a low direct voltage from outside, and only after they are unplugged.

## Devices

<!-- Written by `python tools/upcycling.py`. -->
<!-- devices -->
| Device | Way | State | Next |
|---|---|---|---|
| [IKEA Trådfri gateway E1526](ikea/tradfri-gateway-e1526/README.md) | Open | Analysis | Measure where the contacts on the back lead |
| [Raumfeld Connector 2](raumfeld/connector-2/README.md) | EvolOS on it | Ready to try | A person starts it from the stick and says what the two lights do |
<!-- end -->

## How EvolOS gets onto a device

From the least effort to the most: a way that the maker allows, an update from a page or a stick, starting from a stick, the loader in the chip, a serial port, or exchanging the memory. The AI checks them in this order, looks at the device over USB, and proposes the helper only if that is not enough. If the device is locked, an ESP32 inside or in front of it takes over. All ways with sources: [ADR 0068](../docs/adr/0068-upcycling.md#how-software-gets-onto-a-device).

## The helper

An ESP32-C3 with EvolOS Embedded is our tool for finding out what the contacts of an old device do. It measures voltages and listens to serial ports. EvolOS makes it from a new board when an analysis needs it. How to connect it: [The helper for old devices](../embedded/README.md#the-helper-for-old-devices).

## Add a device

The folder is `MAKER/MODEL`, in small letters with `-`.

| File | Content |
|---|---|
| `README.md` | What is possible, how it goes, and the next step |
| `device.toml` | The facts, so that programs can read them too |
| `SOURCES.md` | Where each fact comes from |
| `ANALYSIS.md` | What an AI found out, with its name, the date and links. It says what nobody has checked |
| `REPORT.md` | Only what a person tried on a real device, with the date |

If a model exists in several versions, each one gets a folder inside. Then run `python tools/upcycling.py`, which checks the files and writes the table above.

### `device.toml`

```toml
name = "Raumfeld Connector 2"
way = "on it"            # on it, in front, connect, parts or open
state = "ready to try"   # analysis, ready to try, works or not possible
next = "What has to happen next, in one sentence"
voltage = 12             # direct voltage from outside, at most 24. Leave it out if nobody has checked it

[[part]]
what = "Processor"
name = "TI AM335x"
evidence = "likely"      # proven, likely or unknown
```

**"Proven" means** that a person saw it on their own device or that the manufacturer says so. What another project found out is likely, until somebody confirms it. **"Works" needs a `REPORT.md`.**

Photos are not in this folder. Until there is a place for them, link to photos that are public already, and name their author.
