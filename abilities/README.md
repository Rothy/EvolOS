# Abilities

An ability is one thing EvolOS can do, such as reading a PDF, resizing an image or sending a mail. It shows up wherever it is needed. This folder is ready for the first one. The [next work packages](../docs/plan.md#next-work-packages) say where we start.

```text
abilities/
  image/
    decode/           contract and tests for reading any image
    encode/           the same for writing
    resize/           works for every format
    formats/png/      implements decode and encode
    formats/svg/      also has its own editing
  document/
    formats/pdf/
  mail/send/
  text/translate/
```

[ADR 0006](../docs/adr/0006-abilities-elements-views.md) explains why the subject comes first and not the media type.

## What belongs to an ability

| Part | Purpose |
|---|---|
| Contract | Inputs, outputs and errors, with a version |
| Manifest | Rights, limits, maintainer and, for formats, the media types |
| Tests | Every implementation has to pass them |
| `impl/<name>/` | An implementation. One is the default, all are replaceable |

## Rules

- Search first. Combine or improve what exists before you add something new.
- One ability does one thing. "Edit image" is too large, "crop" and "resize" are right.
- One folder per pull request. A change to a contract gets its own.
- A media type has exactly one folder.
- Ask only for rights the task needs. Most abilities need no network.
