# ADR 0058: Views are made in Automation and shown on other devices

- **Status:** Accepted by the maintainer on 2026-12-28. Not built yet
- **Date:** 2026-12-28

## Context

[ADR 0048](0048-home-automation.md) and [ADR 0052](0052-automation.md) spoke of dashboards. EvolOS already has [views](0026-views-in-parts.md) that a model builds from a sentence. Two words for one thing confuse people.

The maintainer decided on 2026-12-28:

- **There are no dashboards, there are views.**
- They can be designed in Automation and assigned to devices with EvolOS, where they can be opened.
- Each assignment is never, manual, automatic or forced. Forced is a kiosk: the device starts into the view and shows nothing else, without the chat and the bar at the top.

## Decision

### Four choices for each view and device

| Choice | On the device |
|---|---|
| **Never** | The view is not there |
| **Manual** | It is offered, and a person there adds it to the menu |
| **Automatic** | It is in the menu |
| **Forced** | The device starts into it. No chat, no menu, no bar, no Escape |

A view can also be assigned to a group of devices. What [ADR 0052](0052-automation.md#the-view-builds-itself) says about the view that builds itself holds for the first view of Automation, which is there as the page "Now".

### A forced view

- **It comes back by itself.** If it crashes, it starts again. If the network is gone, it says so and shows how old its values are.
- **It can do only what it shows.** It switches the things that it names and nothing else.
- **It shows nothing else, except that somebody watches.** If a manager of the unit [sees this screen](0073-operate-another-evolos.md), the frame, the sign and a line with the name are above the forced view too, and whoever stands there can end it.
- **There is always a way out for whoever manages it,** and not for others: from Automation at any time, and at the device itself for the case that the network is gone. The second way needs a proof, such as the passphrase of the device. Without it, a wrong setting would lock a screen on the wall forever.

This is an exception to [ADR 0036](0036-web-pages-as-views.md), where Escape always leads out of a view. It holds only for forced views.

### What a device gets

The view and the states of the things in it, over the encrypted connection of the unit. It does not get the other things, the automations or any key. Wishes go to the active EvolOS for automation, which checks them.

## Alternatives

- **A website for each screen.** It needs a server and signing in, and works on foreign tablets. It can follow for [phones](https://github.com/Rothy/EvolOS/issues/52).
- **Only copying views by hand.** Then nobody knows which screen shows an old one.
- **A forced view without any way out.** Simpler, and closer to what the maintainer asked for. But then a mistake means a trip with a USB stick.

## Consequences

- Devices with EvolOS have to be [in the list](https://github.com/Rothy/EvolOS/issues/9) before anything can be assigned to them.
- Small screens with EvolOS Embedded need [another form of views](https://github.com/Rothy/EvolOS/issues/18) and come later.

- The work is in [#76](https://github.com/Rothy/EvolOS/issues/76).

## Open

- What the proof at the device is, as long as there are [no users](https://github.com/Rothy/EvolOS/issues/30).
- Whether a forced view may use sound or wake the screen.
