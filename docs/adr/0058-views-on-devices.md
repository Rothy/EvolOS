# ADR 0058: Views are made in Automation and shown on other devices

- **Status:** Accepted by the maintainer on 2026-12-28. Who can end a kiosk, and how a view is assigned, decided on 2027-01-01. Not built yet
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
| **Forced** | Kiosk mode: the device starts into it. No chat, no menu, no bar, no Escape |

**For a person, forced is called kiosk mode,** the name that everybody knows. There is no other kind of view for it: every kept view can be shown like this, on every device with EvolOS.

**A view is assigned on its own page,** under "Where should this view be shown?". Each EvolOS of the unit is a small screen that shows what happens there. A person selects one and then one of the four choices, or says it: "Show only this on the kitchen tablet". It happens at once. The page of a device in device management only lists what is assigned to it. The maintainer agreed to drafts of this on 2027-01-01.

A view can also be assigned to a group of devices. What [ADR 0052](0052-automation.md#the-view-builds-itself) says about the view that builds itself holds for the first view of Automation, which is there as the page "Now".

### A forced view

- **It comes back by itself.** If it crashes, it starts again. If the network is gone, it says since when, shows the last values in a pale color, and goes on by itself.
- **It can do only what it shows.** It switches the things that it names and nothing else. At first, only those that a person called harmless.
- **It shows nothing else, except that somebody watches.** If a manager of the unit [sees this screen](0073-operate-another-evolos.md), the frame, the sign and a line with the name are above the forced view too, and whoever stands there can end it.
- **Who can end it is a setting of the device.** [Three choices](#who-can-end-a-kiosk) say that.

This is an exception to [ADR 0036](0036-web-pages-as-views.md), where Escape always leads out of a view. It holds only for forced views.

### Who can end a kiosk

The maintainer decided on 2027-01-01 that this follows the same logic as our other choices: "Kiosk mode lokal beenden Nie, Remote only, remote + local bei Einrichtung oder durch das device management setzen lassen". So it is a setting of each device, chosen when it is set up or later in device management:

| Choice | Who ends it |
|---|---|
| **Never** | Nobody. Only a new setup with the stick leads out |
| **Remote only** | Another EvolOS of the unit that manages it |
| **Remote and local** | The same, and somebody at the device |

Our choices for it:

- **Remote only is the default.** Nobody gets out by accident, and a mistake can still be corrected.
- **Never also holds for device management:** it cannot take this choice back from afar, or it would be the same as remote only. So EvolOS says what it means before it holds.
- **Without another EvolOS in the unit, there is nobody for remote only.** Then a kiosk on that device needs remote and local, or a clear yes to never.
- **At the device,** a long press leads to the question. It asks for the passphrase if the device has one, and otherwise only for a yes.
- Whoever unplugs the device or starts it from another stick gets out in any case. This setting is no protection against that.

### What a device gets

The view and the states of the things in it, over the encrypted connection of the unit. It does not get the other things, the automations or any key. Wishes go to the active EvolOS for automation, which checks them.

## Alternatives

- **A website for each screen.** It needs a server and signing in, and works on foreign tablets. It can follow for [phones](https://github.com/Rothy/EvolOS/issues/52).
- **Only copying views by hand.** Then nobody knows which screen shows an old one.
- **A forced view without any way out, or always with one.** Neither fits every device, so it became a setting.

## Consequences

- Devices with EvolOS have to be [in the list](https://github.com/Rothy/EvolOS/issues/9) before anything can be assigned to them.
- Small screens with EvolOS Embedded need [another form of views](https://github.com/Rothy/EvolOS/issues/18) and come later.

- The work is in [#76](https://github.com/Rothy/EvolOS/issues/76).

- **Until [a computer can only be operated](0051-units.md), such a device is a full manager.** It has the whole list of devices, and whoever takes it away can change them. So a kiosk belongs only where everybody is trusted, and EvolOS does not call it safe for other places.

## Open

- Whether a forced view may use sound or wake the screen.
