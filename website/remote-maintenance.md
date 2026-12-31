# Remote maintenance for PCs and microcontrollers

## See how another PC is

Which version runs there, for how long, and what does not work? You see it without a walk. You can also restart it and install a new version. A restart works even if the chat there hangs.

![The card of another computer with its version, and buttons to install a new version and to restart it](wiki:another-computer.png)

## See its screen

Open the other PC and select **See the screen**. Nobody looks in secret: the screen over there gets a yellow frame and says who is looking, and one click there ends it.

![The computer that is seen has a yellow frame, and a line says who sees the screen and how to stop it](wiki:this-screen-is-seen.png)

## Use its mouse and keyboard

Select **Operate**, and what you click and type goes to the other PC, also with nobody there. You write with the letters of your own keyboard. Control and Escape lead back.

Whoever sits at the other PC goes first. As soon as they use their mouse or keyboard, yours wait, and EvolOS tells you so. A click counts only if what you clicked is still at that place. If a click did not count, EvolOS asks you to click again.

![The settings of the computer in the kitchen, operated from another computer. A line there says who operates it and how to stop it](wiki:operate-settings-there.png)

## You decide who may do what

A PC joins once. Both screens show the same six digits, and a person compares them. Then that PC asks what the others may do there: never, ask each time, or always. Only somebody at that PC can allow more.

![EvolOS asks what the other computers may do here: never, ask here or always](wiki:others-may.png)

The AI has no way to operate another PC, and it never sees its screen.

## Update microcontrollers over the network

Boards with [EvolOS Embedded](../embedded/README.md#updates) take new firmware without a cable. Each one takes only firmware from publishers it trusts. If the new one crashes or cannot be reached, the old one starts again by itself. You choose for each device: never, when you say so, or by itself.

## What works today?

| What | Where it was tested |
|---|---|
| See the state of another PC and restart it | With three virtual PCs in QEMU |
| See the screen of another PC | With two virtual PCs in QEMU |
| Install a new version on another PC | Only in tests of the single parts, not between two running PCs |
| Update a board and go back to the old firmware | On a real ESP32 |
| Use mouse and keyboard of another PC | With two virtual PCs in QEMU, not yet with real PCs |

Remote maintenance for PCs is in the code and comes with a version after 0.8.0. All computers have to be in the same network.
