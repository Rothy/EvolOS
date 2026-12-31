# ADR 0059: EvolOS notices what has gone silent, and makes tasks of it

- **Status:** Accepted by the maintainer on 2026-12-28. The tasks are [built](#what-is-built) since 2026-12-30, and sensors make them. The rest of monitoring is not built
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

## What is built

On 2026-12-30: the cell for tasks, the list for people, and the way for a part to have tasks. Automation is the first one that has any.

**A sensor that is [for something](0052-automation.md#what-is-built) makes tasks,** in [`chores.rs`](../../services/automate/src/chores.rs): if its value was wrong for too long, if it sends nothing for 30 minutes, if its firmware cannot say how old a value is, or if its device was removed. If no device is reached for 30 minutes, that is one task and not one for each. A task closes only once something proves that its reason is gone, so a restart closes none. If a person turned the alerts of a sensor off, it makes no tasks. A [group](0056-automation-beside-devices.md#groups) whose windows or doors EvolOS watches has two: a contact is not reached for 30 minutes, or something in it does not exist any more. An open window is only an alert, because it is not work for somebody.

**The cell [`tasks`](../../services/tasks/src/lib.rs) has no rights,** only channels: to the storage, the clock and the chat, and one to each part that can have tasks. The messages are in [`tasks.rs`](../../sdk/protocol/src/tasks.rs).

**The channel says who a part is.** The manager names the part when it connects the two (`Service::TasksOf`). No message contains it, so a part cannot speak for another one, and hears only about its own tasks. The tag Automation is set by the cell for whatever comes from there, and nobody else can use it.

**A part names the cause with a key,** which only it has to understand. The same key is the same task: only its words change, and it keeps its beginning and what a person said. If the part says that the reason is gone, the task closes and stays in the history. After that, the same key begins a new one.

**After a start, a part first hears what it has.** Then comes `Ready`, and it closes what went away while it was not there. So one battery does not become a new task with each restart.

**Only a person says that something is done or not now,** in the list that `show tasks` or the menu opens. Who has a view of their own with the name "Tasks" gets that one with these words. The AI has no action for it. If a person said that a task is done and the reason is still there, it stays done, and the list says that EvolOS has not noticed yet that the reason is gone. A person can open it again.

**Limits for each part,** so that none takes the room of another: 64 tasks whose reason is not gone, 50 finished ones, and 128 messages at once, then four in a second. A new task above that is refused, and the oldest finished one makes room. Longer texts are cut. There is room for four parts.

**The tasks are in `TASKS.DAT`,** in two halves like the settings, so a power cut leaves the one before. Its first byte names the form. What this version cannot read, it never writes over, and the list says so. What a person says is saved at once, what parts say at most every ten seconds. Without a stick, the cell goes on after 30 seconds, says that nothing is saved, and adds what is on a stick that comes later.

### What is left out

- **Most of what is watched:** batteries, and what is silent, not reached or stuck without being a sensor for something. This is [#77](https://github.com/Rothy/EvolOS/issues/77).
- Tasks for one EvolOS only. They do not sync with a passive one, and they do not move with Automation.
- Tasks that people add, other people as operators, projects, reminders and alerts. Since 2026-12-31, an [automation can remind a person](0057-the-net-of-automations.md#what-is-built), which is no task. A date until when is shown, and nothing happens on that day.
- A list in Automation with only its own tasks. The list shows all of them, with their tags.
- Texts stay in the language in which the part wrote them.

### What a taken over part could do

It could fill its own 64 places with wrong tasks, push its own history out, and close its own tasks. The list shows its texts without control characters, but cannot know whether they are true. It learns nothing about other parts and changes nothing of theirs.

### How far it is tested

- On a PC, with messages that we wrote: a part that floods, one that names a task of another one, a restart in the middle of saving, a stick that comes late or takes nothing, and saved data that is damaged, cut off or from a newer version.
- In QEMU, on 2026-12-30, with [`reporter`](../../tests/reporter/src/main.rs), a cell that takes the place of Automation: it adds two tasks and says one of them 200 times. A person closes this one, the power goes, and after the start both tasks are there as they were. The reason of the other one is gone, so it closes by itself. After the cell `tasks` was ended, everything was there again. The scene is `tests/qemu/boot_test.py "keeps tasks after"`.
- **Not tested:** a real PC.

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
- How long the history is kept. For now it is the last 50 of each part, however old they are.
