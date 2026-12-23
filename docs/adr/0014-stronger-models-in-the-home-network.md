# ADR 0014: Stronger models in the home network, chosen by fixed rules

- **Status:** Accepted
- **Date:** 2026-12-23

## Context

The model on the device is small, so that it runs on almost any PC. Many homes have a second computer that can run a much stronger one. EvolOS should use it when it is there and go on without it when it is not. The user must always know who reads what they write.

## Decision

**One connection for all servers.** Ollama, LM Studio, llama.cpp, vLLM and Mistral servers all understand the chat format of OpenAI. EvolOS speaks only this format, so there is no driver for each product.

**Finding a server takes a click or an order.** `Find models` searches only the own network, at most the 254 nearest addresses, and only the ports 11434, 1234, 8080 and 8000. An address can also be written by hand, for example `find models at 192.168.1.30`. Nothing is searched in the background.

**The user agrees once for each server** before the first question goes there. Until then the server is only asked for the names of its models.

**A list decides who answers.** The user orders up to five models. The first one that can be reached answers. If it fails, the next one takes over, and the model on this PC always comes last. A model that failed waits a minute, unless there is no other. The chat shows who wrote each answer and where the next question goes. We do not guess from a question how hard it is: a wrong guess is hard to notice, a list is easy to understand.

**A begun answer stays.** If a server breaks off in the middle, the text stays and is marked as interrupted. Two models never write one answer.

**Two cells, each with half of the power.** The cell `picker` holds the conversation and reads the answers of strangers, but has no rights at all. The cell `network` opens connections only to private addresses that the user or a search named, and does not look at what is sent. The model on this PC has no way into the network, and the picker is the only cell it talks to.

**Every model has the same few powers.** A stronger model may ask for the same [actions](0013-one-list-of-actions.md) as the one on this PC, and the same fixed rules check each wish. A server can therefore only do what fits the words of the user, and what needs consent still asks.

## Consequences

- Connections in the home network are not encrypted. The question before the first use says so.
- With a question about the network, the measured facts go to the model that answers, also to one elsewhere.
- A server is known by its address. If another computer gets the address, EvolOS does not notice yet.
- The list lasts until the PC is switched off, because nothing is saved yet.
- When models take turns, each one gets as much of the conversation as fits.
- If the picker crashes, the chosen models stay, but the model no longer knows the conversation. The chat says so.
- The cloud is the next step on the same way. It needs encryption (TLS) and a safe place for keys first.
