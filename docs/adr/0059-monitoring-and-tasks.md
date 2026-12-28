# ADR 0059: EvolOS notices what has gone silent, and makes tasks of it

- **Status:** Accepted by the maintainer on 2026-12-28. Not built yet
- **Date:** 2026-12-28

## Context

When an inverter or a motion sensor fails, often nobody notices for weeks. A device that sends nothing looks the same as one that has nothing to say.

The maintainer decided on 2026-12-28:

- There is a monitoring mode. It is not about big predictions. It shows **which batteries run low and which devices deliver nothing any more.**
- Automation has a view of tasks for this. They carry the tags **Automation** and **Operator**.
- Managing tasks becomes a cell of its own, which later syncs like the other parts.

## Decision

### What is watched

| Sign | When it counts |
|---|---|
| **Battery** | Below 20 %, or the device itself says that it is low |
| **Silent** | No message for longer than this kind of thing may be silent |
| **Not reached** | The device or its system does not answer |
| **Stuck** | EvolOS wanted something, and it did not happen |

**Every thing is watched from the beginning,** without setting anything up. A person can turn it off for a thing.

**How long silence is normal depends on the kind,** and is a plain number that everybody can see and change:

- A temperature sensor sends regularly. A few hours without a value are a fault.
- An inverter is silent at night. It is judged only between sunrise and sunset.
- A motion sensor is silent when nobody is there. What counts is its regular sign of life, such as the battery value. **If it has none, EvolOS says that it cannot tell,** and suggests walking past it once.

### From a sign to a task

- **One cause makes one task.** If a system with forty things is gone, there is one task and not forty.
- **It closes by itself** when the reason is gone, and stays in the history.
- It says what, since when, what depends on it, and one next step: "The inverter has sent nothing since 09:12. Two automations use it. Check its display."
- An [alert](0052-automation.md#alerts) is how somebody hears about something. A task is what remains until it is done. Most signs make only a task. An alert is added if it protects people or things.

### Tasks are a part of their own

**A cell `tasks` keeps them.** Other parts can add a task and close their own, and see no others.

| Field | Example |
|---|---|
| Title and text | Change the battery of the window sensor |
| Tags | Automation, Operator |
| State | Open, done, not now |
| Origin | The part that made it, and the thing it is about |
| Times | Since when, and until when if there is a date |

- **Automation** says where a task comes from, **Operator** says who takes care of it. More tags can follow.
- It syncs with the [shared standard](0056-automation-beside-devices.md#active-and-passive-once-for-all) for active and passive.
- We begin with what monitoring needs. People, projects and own tasks come later, on the same base.

## Alternatives

- **Learning what is normal with a model.** It finds more, but nobody can say why it spoke up. A number is enough for the usual cases.
- **Only alerts.** They are gone once somebody closed them, and the battery is still empty.
- **Tasks inside Automation.** Quicker, but soon other parts need tasks too, such as an update that waits for a person.

## Consequences

- EvolOS has to keep the last sign of life of each thing over a restart, or everything looks silent after it.
- After EvolOS itself was off, it waits for one normal period before it judges.
- Nobody hears about anything while the active EvolOS is off. A passive one can notice this, which belongs to [units](0051-units.md).

- The work is in [#77](https://github.com/Rothy/EvolOS/issues/77) and [#78](https://github.com/Rothy/EvolOS/issues/78).

- From firmware 0.8.0 on, devices with EvolOS Embedded say for each sensor whether it works, since when, how old its last value is, and how often it went away. EvolOS does not ask for it yet. How full a battery is, they [cannot say yet](https://github.com/Rothy/EvolOS/issues/81).
- A device forgets at each restart which sensors it had. So EvolOS keeps this list itself. If older firmware cannot say how its sensors are doing, this means "unknown" and not "silent".
- **Some faults cannot be noticed.** A button with a broken wire looks like one that nobody presses, and a sensor can deliver wrong values that look new. EvolOS must not promise more.

## Open

- Good numbers for each kind. We begin with careful ones and correct them.
- How long the history is kept.
