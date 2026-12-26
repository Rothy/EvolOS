# ADR 0006: Views are data, abilities get the cells

- **Status:** Accepted
- **Date:** 2026-12-23
- **Changed by:** [ADR 0026](0026-views-in-parts.md)

## Context

In many cases, EvolOS should need no apps. A user says what they need, and the AI puts a view together from one style, elements and abilities. Four questions follow: how to sort abilities, what a view is, what runs in a cell of its own, and how a small model can manage this.

## Decision

### Four building blocks

| Block | What it is | Form |
|---|---|---|
| **Style** | Colors, fonts and measures, the same for the whole computer | Data |
| **Element** | One way to show something, such as text, a button or a list | Reviewed code |
| **Ability** | One thing EvolOS can do, such as reading a PDF | Code with a contract |
| **View** | Arranges elements and connects them to abilities | Data |

These names replace "tooling", "subtool" and "workspace", which the plan used before.

### Abilities by subject, media types as data

- The path is `abilities/<subject>/<ability>/`. Formats are in `abilities/<subject>/formats/<format>/`.
- Media types do not become the folder tree. 77% of the 2,397 [registered types](https://www.iana.org/assignments/media-types/media-types.xml) are in `application`, among them PDF, Word and ZIP. An SVG is an image, XML and text at once, and an MP4 can be [audio or video](https://www.rfc-editor.org/rfc/rfc4337.txt). A format has one folder and names its media types in the manifest.
- A format only reads and writes. Everything else works on the common form behind it, so one "resize" serves every image format, as with the [translators of Haiku](https://www.haiku-os.org/docs/api/classBTranslator.html). Formats such as PDF get their own editing where the common form would lose content.
- "Open" is reading plus showing. "Create" is an empty document plus writing. Neither is an ability of its own.
- The folder is called `abilities`, because "capability" already means a right in this project.

### A view is data, not code

- A view can only name elements and abilities that exist. It is checked before it is shown, with plain text as the fallback. [A2UI](https://a2ui.org/specification/v1.0-a2ui/), [json-render](https://github.com/vercel-labs/json-render) and [Adaptive Cards](https://learn.microsoft.com/en-us/adaptive-cards/) work the same way: showing something must not run foreign code.
- Small models choose a finished view and fill in its slots. Larger ones may compose freely. In [one study](https://arxiv.org/html/2612.34248v1), models with 1.2 and 1.5 billion parameters scored 0.62 and 0.01 for meeting the requirements when they composed freely, and 0.83 and 0.68 when they only filled in slots.

### Cells

- **Each task of an ability gets its own cell,** because the ability holds the rights. The cell ends with the task, and its rights end with it.
- **Each open view gets its own cell for drawing,** with access to nothing but its picture and the abilities it was connected to.
- **The model holds no rights.** It proposes a view and calls, and fixed rules check them.
- **Questions about rights belong to the system.** A view can never draw or answer them. Where possible, choosing is the permission: whoever picks a file grants access to exactly this file, as in [Sandstorm](https://docs.sandstorm.io/en/latest/developing/powerbox/).

So there will be many more cells than today, and the separation gets finer.

## Consequences

- Style and elements are separate from the chat now. The chat is the first view and still a program. It becomes data once there is a renderer for views.
- The first ability shows whether [WIT](https://component-model.bytecodealliance.org/design/wit.html) fits as the language for contracts. It describes neither rights nor behavior, so a contract also needs a manifest and tests.
- We have to measure how much memory a cell costs before we rely on many of them.
