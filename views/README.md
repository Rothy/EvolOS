# Views

A view is what you see for a task. It arranges [elements](../elements/README.md), in the one style of the computer, and connects them to [abilities](../abilities).

[`chat`](chat) is the first view and the home of EvolOS. [`setup`](setup) is EvolOS Setup, where you set the keyboard, the time zone, the language model and the network, and see your hardware. It opens at the first start and through the gear at the top right. [`devices`](devices) is the list of your devices, with a page for each of them. [`automation`](automation) is one list of all their outputs and contacts, sorted by room. [`tasks`](tasks) is the list of what somebody has to take care of. [`player`](player) is the music on a stick, with one bar for what plays. It is in the menu only if a person [installed](../docs/adr/0080-parts-that-come-when-needed.md) it. [`workshop`](workshop) leads from a USB device without a driver to a program for it. All of these run in the cell of the chat. You can change them like every other part.

| You want to change | Place |
|---|---|
| Colors, font sizes and shared measures | [`elements/src/style.rs`](../elements/src/style.rs) |
| How an element looks everywhere, or a new one | [`elements`](../elements/README.md) |
| What the chat shows and where | [`chat/src/view.rs`](chat/src/view.rs) |
| What the chat knows, and what other cells tell it | [`chat/src/app.rs`](chat/src/app.rs) |
| How user and model talk | [`chat/src/app/conversation.rs`](chat/src/app/conversation.rs) |
| What buttons and orders do | [`chat/src/app/actions.rs`](chat/src/app/actions.rs), for Setup [`setup/src/state/actions.rs`](setup/src/state/actions.rs) |
| What the AI can do of what a button does | `reach.rs` in each view, and what is missing in all of them [`chat/src/reach.rs`](chat/src/reach.rs) |
| A page, or something that happens once, for a button, a sentence and the AI | [`sdk/actions/src/page.rs`](../sdk/actions/src/page.rs) and [`job.rs`](../sdk/actions/src/job.rs), with the texts in [`chat/src/orders.rs`](chat/src/orders.rs) |
| How the small model finds an order with short questions | [`sdk/actions/src/tree.rs`](../sdk/actions/src/tree.rs) |
| A setting that a button, a sentence and the AI change in the same way | [`sdk/actions/src/setting.rs`](../sdk/actions/src/setting.rs), and where Setup keeps it [`setup/src/values.rs`](setup/src/values.rs) |
| What mouse and keyboard do | [`chat/src/app/input.rs`](chat/src/app/input.rs), for Setup [`setup/src/state/input.rs`](setup/src/state/input.rs) |
| How the chat builds, opens and changes views | [`chat/src/made.rs`](chat/src/made.rs) |
| How the chat opens web pages | [`chat/src/web.rs`](chat/src/web.rs) |
| How the chat shows what another cell draws | [`chat/src/hosted.rs`](chat/src/hosted.rs) |
| What the page of a device shows | [`devices/src/view.rs`](devices/src/view.rs), about devices that work together [`devices/src/together/view.rs`](devices/src/together/view.rs) |
| What the page of another computer shows | [`devices/src/computer.rs`](devices/src/computer.rs), and what others may do here [`devices/src/access.rs`](devices/src/access.rs) |
| The question and the notice when another computer wants something | [`chat/src/remote.rs`](chat/src/remote.rs) |
| The view of another computer's screen | [`chat/src/afar.rs`](chat/src/afar.rs) |
| Whether a click from another computer still counts here | [`chat/src/hands.rs`](chat/src/hands.rs), and what a button is about in `marks.rs` of each view |
| The bar and the card when another computer sees this screen | [`chat/src/shown.rs`](chat/src/shown.rs) |
| What counts as another question for somebody who sees this screen from elsewhere | [`chat/src/scene.rs`](chat/src/scene.rs), and `question.rs` in each view |
| The card for a device that was just plugged in, and the guess of its Wi-Fi | [`chat/src/arriving.rs`](chat/src/arriving.rs), with its texts in `arriving/words.rs` |
| The page "Wi-Fi" of the devices, and its questions | [`devices/src/wifi.rs`](devices/src/wifi.rs), with its texts in `wifi/words.rs`. What it asks from the keys goes through [`chat/src/devices/wifi.rs`](chat/src/devices/wifi.rs) |
| What the list of things shows | [`automation/src/view.rs`](automation/src/view.rs) |
| What the list of tasks shows and says | [`tasks/src/view.rs`](tasks/src/view.rs) and [`tasks/src/words.rs`](tasks/src/words.rs) |
| What the list of the music and its bar show | [`player/src/view.rs`](player/src/view.rs) |
| Which sentences about music need no model | [`player/src/wish.rs`](player/src/wish.rs) |
| The question before Automation switches something | [`chat/src/automation.rs`](chat/src/automation.rs) |
| How a web page looks | [`page`](page/README.md) |
| Which ready-made views there are, or a new one | [`catalog`](catalog/README.md) |
| What a section of Setup shows | [`setup/src/sections.rs`](setup/src/sections.rs) |
| What Setup knows, and what other cells tell it | [`setup/src/state.rs`](setup/src/state.rs) |

You can look at the result [without starting EvolOS](../docs/testing.md#use-it-by-hand).

## Rules

- A view uses the colors and font sizes of the style and never its own.
- If another view could use a part too, make it an element.
- The AI can do what a person can. A new kind of button says in `reach.rs` how the AI gets there, or EvolOS does not build: [ADR 0079](../docs/adr/0079-the-ai-can-do-what-a-person-can.md).
- A view never asks for rights and never imitates a message of the system.

The views here are programs. A language model can also describe a view in data, which everybody can share safely. The format is in [`sdk/views`](../sdk/views). A strong model on another computer writes it [in parts](../sdk/parts/README.md), with processes that EvolOS runs in its own [interpreter](../sdk/script/README.md). [`made`](made) shows both kinds and does what they say. Each runs in a cell of its own. The chat opens it below the header of EvolOS and keeps the last four running. An older one starts from the beginning.

You can share such a view with everybody, from EvolOS or by adding it to the [`catalog`](catalog/README.md). It needs no programming. A small model picks a view from there and fills in the details, instead of building one.

A web page can be a view too. [`page`](page/README.md) shows it in a cell of its own. So does [`camera`](camera) with the picture of a camera, which is on only while you look at it.

Why: [ADR 0006](../docs/adr/0006-abilities-elements-views.md), [ADR 0020](../docs/adr/0020-views-by-the-model.md), [ADR 0022](../docs/adr/0022-ready-made-views.md), [ADR 0026](../docs/adr/0026-views-in-parts.md), [ADR 0036](../docs/adr/0036-web-pages-as-views.md) and [ADR 0063](../docs/adr/0063-cameras.md).
