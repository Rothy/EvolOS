# ADR 0004: The chat is the desktop

- **Status:** Accepted, provisional
- **Date:** 2026-12-23

## Context

Version 0.1 looked like a command line. Most people know chat windows, and few know a prompt. A classic desktop with icons and windows would contradict the idea of abilities instead of apps.

## Decision

- The first and only window is a chat. It fills the screen and needs no explanation.
- It is an ordinary cell without access to hardware. The display cell gives it a shared picture and sends it keys and clicks.
- An overview shows all cells, their rights and connections, and lets you crash or restart them. No other chat window has this part, so it is where we show what EvolOS is about.
- Fixed commands such as `show cells`, `switch keyboard to German` and `shut down` work without a model, and the model never sees them.
- The chat draws itself. There is no toolkit, no web engine and no window manager.

## Consequences

- There is no place for a second program yet. How other views appear next to the chat is open.
- The model can only write text. Some of it can ask for an action, see [ADR 0013](0013-one-list-of-actions.md).
- There is no screen reader yet, and no input method for languages such as Chinese or Japanese.
