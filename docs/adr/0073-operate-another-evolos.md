# ADR 0073: The managers of a unit operate all its computers

- **Status:** What the maintainer decided is marked. The way to it is proposed. State and orders are built and have passed their tests, also in QEMU. The screen is built and has passed its tests in memory. Its test in QEMU is written, but has not run yet. Nothing of both has run on real PCs. Mouse and keyboard are not built
- **Date:** 2026-12-29
- **Builds on:** [ADR 0027](0027-device-management.md), [ADR 0051](0051-units.md)

## Context

A [unit](0051-units.md) knows its computers, but shows of them only whether they are connected. An update, a restart or a wrong setting needs a walk to that computer. And only one EvolOS of a unit can change anything.

The maintainer decided on 2026-12-29 (translated):

- **State and orders, the screen, and mouse and keyboard are built one after the other.**
- **The join asks for seeing and for operating: never, by manual approval, or always.** Once a computer has joined, it can be operated completely from far away.
- **Joining is the only hurdle.** "Entering words is out of the question. Typing? You have forgotten our principle to think things anew. Why can a device not be taken into the group once, making sure then that it is wanted, and from then on access works? We can put additional protection at the very end of the backlog."
- **More access is given only at that computer.**
- **"Always means always."** A stop at the computer has no waiting time after it.
- **Several managers at once.** "Can several not be active? If several people work in a company and have to do the same... Activating the management on a PC for a group needs a hurdle, but then I can open it no matter where and also work in parallel?"

## Decision

**A computer joins once.** Both screens show the same six digits, and a person compares them. Then the computer asks what the managers of the unit may do there: see its screen, and use its mouse and keyboard, each with never, ask here each time, or always. Nothing is selected beforehand. Whoever closes the question has chosen never. The choice is in its unit later. A computer that was a member before this version starts with never.

**After that, every manager can operate it,** also the one that keeps the order of changes, and also several managers different computers at the same time. One computer is operated by one person at a time. A second one reads who is there and can take it over.

**Operating includes answering the questions on that screen,** also with nobody there and also after a restart. This replaces the older idea that questions are only for whoever sits in front of them.

**Two things need a hand at that computer:** giving more access, and agreeing to somebody who wants to come in. Everything else works from far away.

**Always means always.** Somebody there can end a session with one click. The manager can come back at once, and the computer offers to change the choice. An order to restart is announced there for ten seconds.

**The display shows a session and ends it.** It draws a frame and a sign on top of everything, also of a [forced view](0058-views-on-devices.md), and it copies nothing without them. A click on the sign, or Control + Escape on a keyboard there, ends the session, also if the chat hangs. Mouse and keyboard there always go first.

**A click counts only for what the person saw.** The chat counts what it shows: each view, each dialog, each question. The number travels with the picture and comes back with the click. If another one is on the screen by then, the click is gone.

**Each computer remembers its last visits:** who, when and how long.

**A model never sees it and never does it,** on neither side. There is no action for it.

**How it works.** A manager calls the computer directly on the port of the unit. The cell `devices` proves both sides with the keys of the unit. An order gets its answer, and the connection ends. For a session, both sides hand the open connection to a small cell, so no pixel and no key press passes the cell that holds the keys. The cell that reads the picture has no rights, because the other computer can be hostile. Only what changed on the screen is sent, in tiles without loss. No message contains an address, so a relay in the cloud can follow.

## Steps

| | What a person has afterwards | State |
|---|---|---|
| 1 | See how another computer is, restart it and update it, from every manager | Built, see [what is tested](#what-is-tested) |
| 2 | See its screen | Built, see [the screen](#the-screen) and [what is tested](#what-is-tested) |
| 3 | Use its mouse and keyboard, also with nobody there | Planned |

An order needs the choice for mouse and keyboard, because whoever uses these can do the same. A question on that computer waits for 60 seconds, and then the answer is no. If its chat hangs, the cell `devices` restarts the computer by itself. The orders and the messages are in [`remote.rs`](../../sdk/protocol/src/remote.rs), the direct call in [`direct.rs`](../../sdk/unit/src/direct.rs). Each computer keeps its choice in a file of its own, `UNIT.DAT`, so an older EvolOS can still read its list of devices.

How it works in the code:

- [`managers`](../../sdk/unit/src/managers) in `sdk/unit` makes the calls. All managers share with the unit where each of them can be reached. A manager that has just started, while the active one is off, knows no address until another one calls it. Its page says "Not reached yet" until then.
- [`here.rs`](../../services/devices/src/remote/here.rs) in the cell `devices` decides what is allowed at this computer, and [`there.rs`](../../services/devices/src/remote/there.rs) asks others. An open page asks every ten seconds. During a planned change of the active manager, an order to restart the old or the next one is refused.
- The chat tells `devices` how its computer is, shows the question and the ten seconds, these also above the [question for the passphrase](0070-keys-at-the-start.md), and installs a new version. Each time a manager looks, `devices` asks the chat first. If it says nothing for five seconds, the page says that its chat may hang and does not repeat what was true before. So installing needs a chat that works. A restart does not: if the chat has not shown it after five seconds, `devices` restarts the computer.
- Both computers need this version. For an older one, the page says that it needs a newer version.

### The screen

The messages are in [`session.rs`](../../sdk/protocol/src/session.rs), [`show.rs`](../../sdk/protocol/src/show.rs) and [`talk.rs`](../../sdk/remote/src/talk.rs).

1. A click on **See the screen** opens a view with the cell `afar`. The cell `devices` calls the other computer.
2. The cell `devices` there [decides](../../services/devices/src/remote/session/shown.rs) by the choice of that computer, and asks the person if it says so. Then the manager of the cells starts `remote` there.
3. The [display](../../services/display/src/stage.rs) there draws the frame and the sign, and only then makes a copy of the picture and gives it to `remote`.
4. Both sides hand their end of the open connection to the small cell. `afar` speaks first, both prove the secret, and the picture follows in [tiles](../../sdk/remote/src/tiles.rs).

What holds for it:

- Each computer shows its screen to one manager at a time, and looks at one other computer at a time. It can do both at once: whoever operates it from elsewhere may look at a third computer from there. But a computer that looks lets nobody new in, so nobody can look in a circle. Whoever takes over an empty computer that looks at a third one closes that view first.
- The small cell of the shown computer is [`remote`](../../services/remote), and the one of the manager is [`afar`](../../views/afar). Both have no rights. `remote` can only read the copy of the screen, and `afar` runs in the cell of a view.
- The sign lies in the lower right corner, inside the bar of the chat, so it never covers a button of a view. The bar and the display share its [size](../../sdk/protocol/src/show.rs).
- On a computer that is seen and also looks at another one, Control + Escape stops the first of both, because the display hears it before the chat. The header there names the arrow as the way back.
- The copy never contains the frame, the sign or the pointer. The place of the pointer travels apart, and `afar` draws it.
- A stop there needs only the display and the manager of the cells. The cells `chat`, `remote` and `devices` can hang.
- If the line falls silent, both sides end the session after ten seconds. A slow line gets fewer pictures and no end.
- Both sides of a session prove one secret. The manager makes a new one for each session and sends it with its call.
- A session ends with a reason, so each side can say who ended it. The names in it come from the other computer, so they are cut and never go to a model.
- After the end, the view keeps the last picture until the person closes it. **Connect again** opens the next session.
- Of what the cell `afar` says, the chat takes only the picture and its size. So whoever takes over that cell from the other computer can press nothing and name nothing here.
- A question to the model below the view gets no picture and no text from it. The model reads only that this is the screen of another computer.
- A screen can have up to 4096 x 2304 points. If there is no memory for the copy, the manager reads that this screen is too large, and the display goes on.

### What is tested

- The tests of [`services/devices`](../../services/devices/src/operating_tests.rs) and of the [chat](../../views/chat/src/remote/whole_tests.rs) let two and three computers operate each other in memory, with the real calls, rules, files and views, and with the keys that a person presses. This includes a chat that hangs, an active manager that is off, one that was removed, lost messages, and "never" while a page is open.
- `tests/qemu/boot_test.py "restarts another computer"` does this with three virtual PCs. It passed on 2026-12-30. Updating another computer is not in it.
- For the screen, the same tests of the [chat](../../views/chat/src/remote/whole_tests/sees.rs) go the whole way from the click to the picture, with the real chat, rules, small cells and display. Both screens are compared point for point. They stop a session there with a chat that hangs, break the line and connect again, let two managers want the same computer, and let one computer be seen while it looks at a third one.
- [`tests/session`](../../tests/session/src/tests.rs) runs the main programs of `display`, `remote` and `afar` on a small kernel in memory, and [`tests/devices`](../../tests/devices/src/session.rs) the one of `devices`. There, nobody can write into the copy, and nothing of it is left after a stop.
- `tests/qemu/boot_test.py "sees another computer"` does it with two virtual PCs, also over a slow line, with a chat that hangs and without a screen. **It has not run yet.**
- Two real PCs have not been tested.

## Alternatives

- **Six words or a passphrase for operating.** A lost stick would open nothing. The maintainer decided against it: nobody types.
- **Questions stay with whoever sits there.** Safer, but an empty computer could not be operated, and this is the purpose.
- **Only the active EvolOS operates.** Simple, but two people could not work at the same time.
- **Each computer keeps a connection to each manager.** An order arrives a little sooner, but a company would need hundreds of open connections.
- **A video format or drawing commands.** The first needs much more code. The second fails with web pages and cameras, which are pixels already.

## Consequences

- **Whoever finds the stick of a manager can operate every computer with "always", until somebody removes this manager.** Accepted by the maintainer. Protection that nobody has to type is [issue 86](https://github.com/Rothy/EvolOS/issues/86).
- The operated computer can show a false picture, and it knows what somebody types there.
- A computer needs no monitor for this.
- A computer that is off, or whose kernel stopped, cannot be reached. Nothing switches it on from far away.
- Watching the screens of employees has rules in many countries. That was not examined.

## Not part of this

The cloud, computers outside a unit, sound, clipboard, files, recording, several people on one screen.
