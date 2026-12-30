# ADR 0074: One mixer for all sound, from one headset to a broadcast

- **Status:** Accepted by the maintainer on 2026-12-29. Built: the driver for built-in sound, `sound` with one output and Main, and the player for sound. The rest is not
- **Date:** 2026-12-29

## Context

Every system overwhelms people as soon as there are several microphones and outputs. Either nobody shows who hears what, or it takes a course to understand it. The maintainer likes how VoiceMeeter solves it with inputs, buses and a monitor, and finds it a little too complicated.

Their idea: every input and every view with sound goes to a master, and every output plays it. Whoever needs more separates an output and gets settings of its own for it. The page always looks the same, and a person only changes between the master and the outputs. A cell for sound decides who gets what. The example is the broadcast of a baseball game, with many microphones, some in cameras, and several headphones whose owners sometimes want to hear themselves and sometimes not.

EvolOS has no sound today. A driver from the workshop plays a tone on one chip, and nothing leads from it to other cells.

## Decision

### Words

| Word | Meaning |
|---|---|
| **Input** | A microphone, or a view that plays |
| **Output** | Speakers, headphones, or a view that listens |
| **Main** | The mix that every output plays unless it is separated |
| **Own mix** | A switch on an output. It then has settings of its own |
| **Mute here** | Only in the mix that a person looks at |
| **Mute everywhere** | In all mixes. It wins over everything |

There is one Main. Whoever needs several uses own mixes.

### What happens by itself

- **What plays goes to Main at once.**
- **A microphone is muted in Main at first.** One click changes it. Otherwise speakers howl, and everybody hears their own voice late.
- **An own mix begins as a copy of Main,** so nothing changes until a person changes it.
- **A new input is muted in every own mix** and marked "New", so that nothing slips into a stream.
- **Settings belong to a device** and wait for it. An own mix never jumps to another output when its headphones are unplugged.

With one headset, the page shows one volume, one microphone and what plays. Tabs for the mixes appear only if there is more than one output.

### Who may do what

- **Playing and listening are separate rights.** A new view may play. It may listen only after a yes from a person.
- **A view that listens gets a mix of its own** with only the microphone that was allowed. It never hears itself, so there is no echo in a call.
- **Getting Main is a stronger right,** because it contains calls and other views. EvolOS asks each time, for example for a recording.
- **A sign says who listens,** with one click to stop. The display draws it, so that no view can cover it, also in a [forced view](0058-views-on-devices.md).
- **Mute everywhere stops the microphone itself,** not only its slider.

### How it is built

- **Drivers pass on sound and know nothing else.** Mixing is in one service `sound`, which has no network and no storage. Recording is a cell of its own.
- **Shared memory carries the sound,** messages carry only positions. Mixing happens at 48 kHz with 32-bit floating point numbers.
- **Each output runs by its own clock.** The service adapts every input to it. Two devices are never exactly equally fast, and without this they would click after a few minutes.
- **Built-in sound comes first,** then USB headsets. One driver serves the whole class HD Audio.

### The player

- **It is as calm as possible.** A list of the music, and one bar with play, position and volume. Everything else is a sentence, such as `jump to minute three`.
- **It is open for formats, and MP3 matters most.** [Symphonia](https://github.com/pdeljanov/Symphonia) decodes MP3, FLAC, Ogg Vorbis and WAV. It is written in Rust, without a library in C.
- **The cell `player` has no rights,** because strangers make the files. The `storage` lends it the one file that a person opened, only to read. A file that takes the cell over learns nothing about the others and can tell nobody.
- **It needs the standard library of Rust,** like the cell for web pages. Both use [the same small part](../../sdk/std) of it.
- **Nothing is searched before a person wants music.** Then EvolOS looks on everything that can be plugged in, not on the disks inside the PC, which can hold another system.
- **A folder plays to its end,** then it is quiet.

### Hearing yourself comes later

We estimate 40 to 60 ms from the microphone to the headphones, because drivers look for news only every 4 to 5 ms and work with a reserve. Hearing yourself needs less than about 10 ms. We measure first and then decide about the kernel. Until then, people hear themselves through their audio interface, if it can do that.

## Steps

The [roadmap for sound](https://github.com/Rothy/EvolOS/issues/100) has them in order.

## Alternatives

- **Microphones on Main from the beginning,** as first planned. Simpler to explain, but it howls with speakers.
- **A grid of all inputs and outputs.** It shows everything at once, and nobody wants to read it.
- **Several masters.** Own mixes can do the same with one word less.
- **Views get Main and filter it themselves.** Then each view could listen to everything.
- **Continue with the driver from the workshop.** It serves one chip and plays a tone that the hardware repeats alone.

## Consequences

- The service hears everything, so it gets no other rights.
- Echo from speakers into the microphone is not removed at first. EvolOS warns when a microphone is turned on for speakers.
- A broadcast also needs several cameras at once and a video stream, which EvolOS does not have.

## Open

- Whether the timing of the kernel is enough for sound without gaps while the model works. The first driver counts them.
- Whether the player gets Opus, which Symphonia does not know, and AAC, which has patents.
- How quiet Main gets when many inputs are loud at once.
