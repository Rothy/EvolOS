# ADR 0013: One list of actions for people, models and programs

- **Status:** Accepted
- **Date:** 2026-12-23

## Context

The model could only talk about the PC. To let it change something, for example the keyboard layout, it needs to know what exists and how to ask for it. The Model Context Protocol (MCP) is the common way to describe this. Does EvolOS need an MCP server inside for its own settings?

## Decision

**The form of MCP, without a server inside.** Every action is described once in [`sdk/actions`](../../sdk/actions/src/lib.rs): a name, a text and the allowed values, exactly like a tool of MCP. A button, a written command and the model all lead to the same action. Cells already have safe channels between them, so a second protocol inside would only add work and another way in.

**An action is a wish.** Fixed rules decide:

- Only actions from the list exist, and only values that fit are accepted.
- The model learns about an action only if the question is about it. Models with a few billion parameters choose better from a short list.
- A sentence that only asks, such as "Who invented the keyboard?", never leads to an action.
- An answer counts only if it is nothing but one call. An example inside a text does nothing.
- Each action says when the user has to agree: never, if somebody else asked, or always. Restarting, switching off and a fixed address always need it.
- Restarting and switching off need an order. "My friend had to restart the race" is none.
- A value must come from the user, an address also from the network. If the model makes one up, it is refused. For a name server, the router takes its place. There are only two keyboard layouts, so "Change my keyboard" means the one that is not in use.

**Small things need no cell.** [ADR 0006](0006-abilities-elements-views.md) gives each task of an ability a cell of its own, because the ability holds rights. Changing a setting of a part that is already running gives nobody new rights. Abilities will describe themselves with the same form.

## Consequences

- The first actions are the keyboard layout, the address, restarting and switching off. A new setting is one entry in the list and one place that carries it out.
- A test with the real model gives orders, asks questions and makes statements. It fails if a question or a statement leads to an action, or if less than nine in ten are right.
- Programs outside can use the same list later through a thin bridge that speaks MCP. It needs a way to sign in first.
- Words that show what a question is about are written by hand. They are English, for the keyboard also German, because whoever needs that layout may ask for it in German. Orders without any of them, such as "switch it back", are not recognized.
