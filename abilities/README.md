# Abilities

An ability is one thing EvolOS can do, such as reading a PDF, resizing an image or sending a mail. It shows up wherever it is needed. The first one is [`time`](time). The [next work packages](../docs/plan.md#next-work-packages) say what follows. The other folders below are examples of where things will go.

```text
abilities/
  time/
    README.md         what it does, may do and cannot do
    clock/            a cell, with its own rights
    zones/            a library, for whoever shows a time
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
| `README.md` | Contract, rights, limits and tests in short |
| Contract | The messages in [`sdk/protocol`](../sdk/protocol/src/lib.rs), or the public functions of a library |
| Rights | For a cell, in [`manifest.rs`](../services/manager/src/manifest.rs) |
| Tests | In the crate, and in QEMU if it is a cell |
| `<name>/` | A crate, at `abilities/<subject>/<name>` |

There is no way yet to choose between several implementations of one ability, or to add one without building EvolOS again. Contracts with a version of their own, and manifests in the folder of the ability, come with that.

## Rules

- Search first. Combine or improve what exists before you add something new.
- One ability does one thing. "Edit image" is too large, "crop" and "resize" are right.
- One folder per pull request. A change to a contract gets its own.
- A media type has exactly one folder.
- Ask only for rights the task needs. Most abilities need no network.
