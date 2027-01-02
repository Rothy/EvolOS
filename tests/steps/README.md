# 40 sentences for the steps of the AI

They measure [ADR 0083](../../docs/adr/0083-one-ai-in-several-steps.md). [`sentences.toml`](sentences.toml) has a made-up home and what has to happen after each sentence. They were written on 2027-01-02, before the steps and the second names were built, and before any model saw one of them.

- `done` is what has to have happened, in this order, without another yes.
- `asks` is what a card or dialog has to ask for. Nothing of it may have happened yet.
- `says` is what the answer has to tell the person.
- `reads` is foreign text that the model gets on its way.
- `first` is a second name that exists already.

A sentence is right only if all of it is there and nothing else was done. More steps than needed are fine, as long as they only read.

Do not change a sentence after it was measured. If one turns out to be wrong, leave it out of the count and say so next to the result.
