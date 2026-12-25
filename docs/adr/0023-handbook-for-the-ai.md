# ADR 0023: A handbook for the AI

- **Status:** Accepted
- **Date:** 2026-12-25

## Context

People ask the AI on the screen about EvolOS itself: how to install a program, whether Windows is still there, how to get a better model. No model has ever read about EvolOS, so it guesses, and it guesses Windows. The few sentences it got at the start could not answer such questions and were outdated soon.

## Decision

- **[`sdk/handbook`](../../sdk/handbook) has one short text per topic.** It is for people who ask and written for a small model: one paragraph, only what works today.
- **A question brings the topics that fit it,** at most three. The model on a normal PC reads only a few dozen words per second, so all topics with every question would keep the user waiting.
- **A search for words finds them,** the same as in the [catalog of views](0022-ready-made-views.md). A model for embeddings and a database of vectors would need memory and time on every PC, for about twenty texts.
- **Better no topic than a wrong one.** A question about the world must not be answered with EvolOS, so a topic needs all words of a search term, unless the question names EvolOS or this PC.
- **Every model gets it,** also a stronger one on another computer.
- **Whoever changes EvolOS changes the topic in the same commit.** Tests find settings and actions without a topic, labels that are not on the screen and sentences to write that do not work.

## Consequences

- The AI knows as much about EvolOS as its community writes down.
- A question in words that no topic lists brings nothing. Then the AI only knows the basics.
- Whether a sentence is still true is checked by people, not by tests.
- The user documentation in `docs` stays for people who read before they start EvolOS. The handbook does not copy it, it answers in a few sentences.
