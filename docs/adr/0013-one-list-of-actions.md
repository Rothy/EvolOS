# ADR 0013: One list of actions for people, models and programs

- **Status:** Accepted
- **Date:** 2026-12-23, changed 2026-12-25: every message can be an order

## Context

The model could only talk about the PC. To let it change something, for example the keyboard layout, it needs to know what exists and how to ask for it. The Model Context Protocol (MCP) is the common way to describe this. Does EvolOS need an MCP server inside for its own settings?

## Decision

**The form of MCP, without a server inside.** Every action is described once in [`sdk/actions`](../../sdk/actions/src/lib.rs): a name, a text and the allowed values, exactly like a tool of MCP. A button, a written command and the model all lead to the same action. Cells already have safe channels between them, so a second protocol inside would only add work and another way in.

**An action is a wish.** Fixed rules decide:

- Only actions from the list exist, and only values that fit are accepted.
- Every short message can be an order. The model sees all actions, in exactly the form it learned them in. A first version named an action only if fixed words in the question fitted. So "Keyboard umschalten" or "I am in Tokyo now" led to an explanation instead of an action.
- **The model on this PC looks for an order and talks in two separate places.** First it sees only the actions and the message, and decides whether this is an order. If not, it answers in the conversation, which knows no actions. With both in one place, a small model did half of the everyday requests in our test not at all: it refused to write a shopping list, because no action does that. Without the actions it did all of them.
- **A model on another computer does both in one place**, so its instructions say more clearly that most messages are no orders. In our test with 40 messages, `gemma3:4b` in Ollama got all of them right. With the instructions for orders it was 22, because it answered even "What is the capital of Italy?" with an action.
- The answer has to begin with a call, and only the first one counts. An example inside a text does nothing. What a person writes can never become the special mark that begins a call.
- A small model often hesitates and explains what it could do. If a call is at all likely as the start of an answer, EvolOS lets it make the call. It then writes names and values without chance.
- Each action says when the user has to agree: never, if somebody else asked, or always. Restarting, switching off and a fixed address always need it. A model may switch the keyboard or the time zone without asking only if the user wrote about the keyboard, or about the clock and this place. So a model that misunderstands a sentence shows a card, opens a page of Setup, or at worst changes the setting the sentence was about.
- A value must come from the user, an address also from the network. If the model makes one up, it is refused. For a name server, the router takes its place. There are only two keyboard layouts, so "Change my keyboard" means the one that is not in use.

**Small things need no cell.** [ADR 0006](0006-abilities-elements-views.md) gives each task of an ability a cell of its own, because the ability holds rights. Changing a setting of a part that is already running gives nobody new rights. Abilities will describe themselves with the same form.

## Consequences

- A new setting is one entry in the list and one place that carries it out.
- A test with the real model gives orders, asks questions and makes statements in English and German. It fails if one of them wrongly leads to a restart, to switching off or to another address, or if less than nine in ten are right.
- The list costs the model on this PC about 1,000 tokens to read, once. It reads them after the start, while nobody asks, so the chat is ready sooner. The second place takes about 150 MB of memory.
- An order in a few words such as "And back again" says too little, because the look for an order does not know what was said before.
- Sometimes an ordinary sentence leads to a harmless action, such as opening the settings.
- Programs outside can use the same list later through a thin bridge that speaks MCP. It needs a way to sign in first.
- With the next question, the model hears what it did last. It does not go on by itself after an action, so it cannot plan several steps yet.
