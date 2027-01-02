# ADR 0073: The managers of a unit operate all its computers

- **Status:** Accepted by the maintainer on 2027-01-02. What was decided before is marked. State, orders, the screen, and mouse and keyboard are built and have passed their tests, also in QEMU. Nothing of it has run on real PCs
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

**A click counts only for what the person saw.** The chat counts what it shows: each view, each dialog, each question, and what can be clicked in it. The number travels with the picture and comes back with the click. If something else is at that place by then, the click is gone. What moves elsewhere on the screen does not matter.

**Each computer remembers its last visits:** who, when and how long.

**A model never sees it and never does it,** on neither side. There is no action for it.

**How it works.** A manager calls the computer directly on the port of the unit. The cell `devices` proves both sides with the keys of the unit. An order gets its answer, and the connection ends. For a session, both sides hand the open connection to a small cell, so no pixel and no key press passes the cell that holds the keys. The cell that reads the picture has no rights, because the other computer can be hostile. Only what changed on the screen is sent, in tiles without loss. No message contains an address, so a relay in the cloud can follow.

**A restart from far away keeps the password of the Wi-Fi for one start.** The maintainer decided this on 2026-12-29: "When somebody restarts a PC from far away, it keeps the password of its Wi-Fi readable for that one start, so that it comes back without a person. This is always so and needs no setting." [Below](#back-into-the-wi-fi) is how, and what it costs.

## Steps

| | What a person has afterwards | State |
|---|---|---|
| 1 | See how another computer is, restart it and update it, from every manager | Built, see [what is tested](#what-is-tested) |
| 2 | See its screen | Built, see [the screen](#the-screen) and [what is tested](#what-is-tested) |
| 3 | Use its mouse and keyboard, also with nobody there | Built, see [mouse and keyboard](#mouse-and-keyboard) and [what is tested](#what-is-tested) |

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

### Mouse and keyboard

A click on **Operate** opens the same view as **See the screen**, and what the person does in it goes to the other computer. The messages are in [`hand.rs`](../../sdk/protocol/src/hand.rs), [`show.rs`](../../sdk/protocol/src/show.rs) and [`talk.rs`](../../sdk/remote/src/talk.rs). The two rules that can refuse a click are in the [chat](../../views/chat/src/hands.rs) that is operated and in [`afar`](../../views/afar/src/operating.rs), and the row for the window is in the [display](../../services/display/src/far.rs).

**The way of a click.** The chat of the manager gives it to `afar`, which gives it a number and the number of the picture that the person saw. `remote` finds the scene of that picture, the display puts the click into the row for the window, and the chat there decides whether it counts. The answer goes the same way back. It comes from that chat and not from the display, so the person notices a chat that hangs. No number changes on the way, and nothing is sent twice: if the line breaks, what is on its way is gone. The display gives the chat one after the other and waits for each answer, so after a stop at most one click is still on its way.

**Which picture counts.** Nobody reacts within a tenth of a second, so a click in the first moment of a picture is for the one before. For a card that came by itself, this moment is half a second long. It ends also if a newer picture comes meanwhile, so a screen on which something moves can be used. It begins again when the view was covered.

**What is at that place** is decided by the chat that is operated. It keeps what could be clicked in its last scenes, and compares the place in the scene that the person saw with the same place now: which action it is, and what it is about. A row in a list is about its entry and not about its number.

| What came | It counts if |
|---|---|
| A click on something of EvolOS | The same action about the same thing is there in both scenes |
| A click in a view with a cell of its own, such as a web page or a camera | The same view is there in both scenes, and the picture below the pointer did not change all of a sudden: calm for a second, then new after the person saw it, with the pointer already there |
| Enter, Space, Tab, Escape and the arrows | The same view, dialog and question are open in both scenes. For Enter and Space, what they press now also has to be what the last key or click chose, or what was chosen when this dialog opened. A key that only scrolls or writes chooses nothing |
| Letters and all other keys, a space that only writes, the wheel | Always. The view of the person sends no letter while it is open whether it goes to the right place, see below |

An unknown scene counts for no click. A refused click takes its release with it. The person reads "Your last click did not count. Please click again. Until then, nothing you type arrives."

**Letters after a click or a key that did nothing are lost too.** Whoever writes a name, presses Tab and writes a password does not wait for the picture. If the Tab was dropped or refused, the password would stand in clear text in the field of the name. So this holds:

- After a click, or a key in the third row of the table, that was dropped or refused, nothing that the person types arrives until another click or such a key has worked. A click made at any time after the lost one does it, because it says by itself where the person wants to go. A key does it only if the person can have read of the loss, because a second Tab after a refused first one leads into the wrong field. So it counts only if the sentence has been there for a second, and the person has pressed no key for a second and written nothing for two. Whoever writes on, or presses one Tab after another, does not look there, and a key before that is lost too. The sentence for a lost key is "A key did not count. Please click where to go on. Until then, nothing you type arrives." It asks for a click because the last key can be another one by then, or one that worked.
- No letter leaves before each click and each such key before it has its answer. Over a good line that is one way there and back after a Tab, and nothing is lost by it. A space between letters is a letter here: if it does not write, those before it did not either. So words do not wait for each other.
- A space makes up only for a lost space. In a field it would just write, and nobody could tell that from a button that was pressed.
- After somebody there had mouse or keyboard, letters need a click or such a key as well, also if none was lost. Somebody there may have chosen another field. The person reads "Please click where to go on. Until then, nothing you type arrives." Only whoever has not clicked or typed yet has no field in mind, and needs nothing. The same holds after a card of this computer covered the view, because it may have taken a Tab.
- A double click, or Enter, Space or Escape twice, is a habit. If the second one comes within half a second and is refused, but the first one worked, nothing is lost and nothing is said: the first one led where the person wanted to go. Tabs and arrows are not among them, because two lead further than one.
- The person reads the same if more than one key that leads somewhere may be missing.
- If only letters are missing, because more than 64 waited, the place is still right. The ones after them are lost too, until the connection works again and the person has read "Not everything that you typed arrived. Please check the text there." A Tab, or a shortcut such as Control + K, that finds no room is not only a letter: after it, the place is not right any more.
- If one answer stands for several clicks and keys, the first reason counts. If that is a key, nobody knows which one it was, or whether a click after it worked. So the person is asked for a click.

The rule is only in `afar`. The other computer cannot have it: it does not hear of what `afar` dropped, it does not know what the person had read when they pressed Tab again, and it cannot say whether a space wrote. A sentence that is too long for the header is above the picture.

What else holds for it:

- **A slow line collects no clicks.** If something has no answer for a second, `afar` sends no click and none of the keys in the third row of the table. Letters wait, at most 64, and so does a space or a Tab right after one of them. Without that Tab, the next word would go into the field before it. A key that only waits for the letters before it is not late as long as each answer comes in time, so a column of numbers with an arrow after each one arrives whole. Movements are only sent after the last one was answered. Until the connection works again, the person reads "The connection is slow. Your last click or key has not arrived yet." After that they read what did not count.
- **No key and no button can stay down.** Each press of a key is one message, and the manager repeats a held key. The place of a held button comes each half second. After two seconds without it, or at the end of the session, the display lets go, and nothing is pressed. If the session goes on, the next that arrives of this press says that nothing came of the click. A button that was let go does nothing until it was up once.
- **A hand there goes first.** After a key, a button, the wheel or a movement of more than 40 points there, everything from far away is dropped for two seconds, and as long as a button is down there. A button that was held far away is up before the one there goes down, so the click there always counts. A mouse that only trembles does not count, and a finger on a screen there presses where it is, not where the pointer from far away is. The person reads "Somebody at Kitchen is using it. Your mouse and keyboard wait."
- **Every key belongs to the other computer,** also Tab and Escape. Only Control + Escape stays here and closes the view. A question of this computer goes before both. If this computer is itself operated or seen, its display takes Control + Escape first, and the arrow in the header is the way back.
- **The letters are those on the keys of the person.** The name of the layout travels with the call. If that computer does not know it, its own layout counts.
- **The sign is only for a hand there.** It is not in the picture, and a click from far away at its place does nothing. The X in the bar is in the picture. From far away it closes the session as if the person had closed the view. So nobody reads that somebody there stopped it, and that computer does not ask what should be allowed from now on.
- **A restart keeps the password of the Wi-Fi** if mouse or keyboard from far away ordered it, whichever button or wish it was, and also for an update. Before that computer switches off, leaves its unit or changes its network, the question there says that nobody reaches it from elsewhere afterwards. In the settings of the network and of the Wi-Fi, where no question comes, the page says it. Whoever allows less, or removes the EvolOS at which they sit, reads there that this ends their connection.
- **What needs a hand there:** a choice that allows more, and the card with the six digits that lets a computer into the unit. Both say so on that screen. Everything else works, also the question for the passphrase.
- **Only the manager of the cells decides** whether a session may operate. The display gets another service for it, and drops everything on the one for seeing.

**Known limits.** A dialog inside a web page is no scene, so only the rule for the picture below the pointer covers it. If the operated computer itself operates a third one, a click for the third one is compared with what the second one saw last, which can be a moment newer than what the person saw. A program there can move the focus by itself between two letters, and then the next ones go there, as for somebody who sits at it. If an answer takes longer than the two seconds after a hand there, somebody can choose another field there while letters are on their way, and the last of these can go into it. If letters are missing and a key after them did nothing as well, the person reads only about the key. Whoever stops for two seconds, or for one second between two Tabs, does not look above the picture and goes on with a Tab writes into the wrong field, because nobody can tell them from a person who has read it. The same holds for whoever reads that they should click, and presses a key instead. Whoever presses Enter twice within half a second on purpose, for two steps, and goes on writing without looking, writes where the first one led. If one answer stands for both clicks of a double click, or for both Enters, nobody knows whether the first one worked, so the person is asked for a click. After **Connect again**, nothing is known of a Tab that was on its way when the line broke, so the first letters go to the field that has the focus in the new picture. As long as the mouse button is down, no key leaves, because a click chooses something only when the button is up, and the header does not say so. The letters come then. A Tab, Enter, Escape or arrow that waits for a second is dropped, and the person reads that afterwards. So a game that needs keys while the button is down does not work, and Escape ends no long drag. A mouse that somebody there only moves also costs the one far away a click. Letters after a Tab, an Enter or an arrow wait for its answer. If each answer takes a third of a second, and somebody presses such a key after each letter, what they do arrives later and later. After 64 letters that wait, the next ones are lost, and the person reads that. A click that waits behind them for more than a second is dropped.

### Back into the Wi-Fi

The password of a Wi-Fi is in the [file of keys](0066-wi-fi.md), which nobody opens after a restart from far away. A PC that is reached over Wi-Fi was lost for its managers then, until somebody went there.

| | What happens |
|---|---|
| The order | It is `RestartFromAfar`, for the PC a different message than the restart of a person. It comes from the chat after the ten seconds, or from `devices` if the chat hangs |
| With a cable too | The password is kept all the same. A PC can be in two networks at once, and its managers only in the one of the Wi-Fi |
| Writing | The manager of the cells asks `wifi`. The name and the password of the network in use go through `keys` to `storage`, over channels that exist anyway, and into the file `RESTART.DAT` |
| The restart | It comes as soon as `storage` is done, and after ten seconds in any case. If the stick takes nothing or a cell hangs, the PC restarts as before, only without the password |
| The next start | `storage` reads the file and overwrites both copies in it before it gives the password to `keys`, and so to `wifi`. While the stick does not take that, nobody gets the password. Whether the PC then gets into the Wi-Fi makes no difference |

**A chat that hangs changes nothing.** None of these cells asks it for anything.

**A new version on its first start leaves the file** until it is clear that it works, about half a minute. Then the file is overwritten. If the new version goes back to the one before, that one finds the file and uses it up.

**What is true and what is not:**

- The password is readable on the stick or disk from the moment of writing until the next start of EvolOS, and for a new version until it works. Whoever takes the stick in between can read it. If the power goes in between, the next start uses it up, whenever that is.
- A stick that can still be read but takes nothing any more keeps the password. EvolOS does not use it then, because it would work for every later start too. This PC waits for a person.
- Overwriting is not erasing. A USB stick or an SSD can write to another place inside and keep the old block for a while. EvolOS cannot see or change that. Somebody who takes the memory apart could find the password.
- **A power cut, a crash and a restart by a person write nothing.** After them, a PC with only Wi-Fi still waits for a person.
- **An open network is not kept.** It has no password, and it needs [a new yes after each start](0066-wi-fi.md). A stick without the file keeps nothing either. EvolOS creates it at the first start with this version. The page of the computer warns in these cases before a restart, unless a cable leads into the same network as the Wi-Fi.
- The file is of this EvolOS alone. An installation copies it empty, and no view, model, log or other computer gets its content. An older EvolOS ignores it, so it would stay there until a newer version starts again.

### What is tested

- The tests of [`services/devices`](../../services/devices/src/operating_tests.rs) and of the [chat](../../views/chat/src/remote/whole_tests.rs) let two and three computers operate each other in memory, with the real calls, rules, files and views, and with the keys that a person presses. This includes a chat that hangs, an active manager that is off, one that was removed, lost messages, and "never" while a page is open.
- `tests/qemu/boot_test.py "restarts another computer"` does this with three virtual PCs. It passed on 2026-12-31. Updating another computer is not in it.
- For the screen, the same tests of the [chat](../../views/chat/src/remote/whole_tests/sees.rs) go the whole way from the click to the picture, with the real chat, rules, small cells and display. Both screens are compared point for point. They stop a session there with a chat that hangs, break the line and connect again, let two managers want the same computer, and let one computer be seen while it looks at a third one.
- For mouse and keyboard, the tests of the [chat](../../views/chat/src/remote/whole_tests/operates.rs) go the whole way from the mouse here to the button there and back to the picture. They click, drag, write with another layout, answer the question for the passphrase and restart a computer that comes back. A card opens and a list moves while the click is on its way, somebody there takes the mouse, the line breaks with the button down, the chat there hangs, and one operates a third computer through a second one. Nothing is pressed by mistake in any of them. In a form with several fields, a Tab, an Enter and a click are dropped or refused while the person writes on, also with the next Tab or with ten of them, and nothing of it is in any field. The same holds if a Tab finds no room, if somebody there chooses another field, and if a card here takes the Tab. After a double click, and after Enter or Escape twice, the person writes on and all of it arrives.
- In [`afar`](../../views/afar/src/operating/tests.rs) and [`remote`](../../services/remote/src/showing/tests/together.rs), a person clicks, presses and writes at random over a line that is slow or loses its patience, the window refuses at random, and somebody there clicks elsewhere. The person writes on without looking until they stop for two seconds, or for one second after any other key. Some do a click or an Enter twice. No letter is ever in a field that they did not mean. Fast writing over a good line loses nothing, also with a Tab after each word and while the picture changes all the time. Whole sentences and a held space lose nothing if each answer takes 900 ms.
- `tests/qemu/boot_test.py "operates another computer"` does it with two virtual PCs and nobody at the second one: a click, letters with another layout, a card that opens while a click on "Shut down" is on its way, a line that breaks with the button down, and a restart after which the first one operates it again. It passed on 2026-12-30. The same keys and clicks also run in memory, in the same order.
- [`tests/session`](../../tests/session/src/tests.rs) runs the main programs of `display`, `remote` and `afar` on a small kernel in memory, and [`tests/devices`](../../tests/devices/src/session.rs) the one of `devices`. There, nobody can write into the copy, and nothing of it is left after a stop.
- `tests/qemu/boot_test.py "sees another computer"` does it with two virtual PCs, also over a slow line, with a chat that hangs and without a screen. It passed on 2026-12-30.
- [One test](../../services/wifi/src/wifi/tests/whole.rs) goes from the order at the manager of the cells to being in the Wi-Fi again, with the real code of `wifi`, `keys` and `storage`, a made-up access point and a stick in memory. It includes a new version that goes back, a stick that takes nothing, and a second start. QEMU has no Wi-Fi card that EvolOS knows, so the scenes there only show that a restart from far away, updates and the file of keys still work. The way of a password through the running cells was compiled, but never run.
- Two real PCs have not been tested, and neither has a real Wi-Fi card.

## Alternatives

- **Six words or a passphrase for operating.** A lost stick would open nothing. The maintainer decided against it: nobody types.
- **Questions stay with whoever sits there.** Safer, but an empty computer could not be operated, and this is the purpose.
- **Only the active EvolOS operates.** Simple, but two people could not work at the same time.
- **Each computer keeps a connection to each manager.** An order arrives a little sooner, but a company would need hundreds of open connections.
- **Keep the password of the Wi-Fi readable all the time.** The PC would also come back after a power cut. But then everybody who finds the stick has the password, on every day and not only during a restart.
- **Ask before each restart, or a setting.** The maintainer decided against it: nobody should have to know about this.
- **Encrypt it with a key beside it.** Whoever takes the stick has both. The TPM of the PC could hold such a key. EvolOS has no driver for it yet.
- **Leave it in memory over the restart.** Many PCs clear the memory, and none promises to keep it.
- **A video format or drawing commands.** The first needs much more code. The second fails with web pages and cameras, which are pixels already.

## Consequences

- **Whoever finds the stick of a manager can operate every computer with "always", until somebody removes this manager.** Accepted by the maintainer. Protection that nobody has to type is [issue 86](https://github.com/Rothy/EvolOS/issues/86).
- The operated computer can show a false picture, and it knows what somebody types there.
- A computer needs no monitor for this.
- A computer that is off, or whose kernel stopped, cannot be reached. Nothing switches it on from far away.
- Watching the screens of employees has rules in many countries. That was not examined.

## Not part of this

The cloud, computers outside a unit, sound, clipboard, files, recording, several people on one screen.
