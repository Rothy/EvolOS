# ADR 0024: What EvolOS built is shared through GitHub, in the name of the person

- **Status:** Accepted
- **Date:** 2026-12-25
- **Changed by:** [ADR 0026](0026-views-in-parts.md), [ADR 0038](0038-shared-drivers.md)

## Context

EvolOS builds a view when the [catalog](0022-ready-made-views.md) has none that fits. Such a view stays on one PC, although somebody else has the same wish. [The plan](../plan.md#6-ai-assisted-builder-find-create-test-share) wants people to share what was built for them, voluntarily. Until now EvolOS sent nothing that a person wrote to the internet.

A contribution needs somebody who answers for it, a check, and a maintainer who merges it. The stick can be lost or copied, so nothing on it may open an account, and a key shared by all sticks would belong to nobody and could be abused by everybody.

## Decision

**Each kind of part has its own setting: always, ask or never.** The kinds are views, elements, processes and logic, abilities and drivers. All of them start with "always", see [below](#sharing-is-on-at-first).

**What the model built gets a flag, and EvolOS asks when the person leaves it.** Right after building, nobody knows yet whether it is any good. The question lists everything with a flag, and shows on request the whole view. EvolOS takes out letters that nobody can see. "Not now" is final for the question, the button below the view stays. A ready-made view that the model only filled in has no flag, because everybody has it already.

**"Always" still asks in two cases:** when nobody is signed in, and when a text looks like an e-mail address or a phone number.

**Only the view is sent.** Not the wish, not the chat, nothing about the PC. The model cannot share: there is no such action for it, only a button for a person.

**The person signs in with a code on another device.** EvolOS shows a short code, and the person enters it at GitHub, on a phone for example. No password is ever typed into EvolOS. This is the [device flow](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-a-user-access-token-for-a-github-app) of a GitHub App that may do one thing in one repository: write issues in `Rothy/EvolOS`. An OAuth app would have needed the right to change all public repositories of the person.

**The key that GitHub returns stays in memory.** It is valid for eight hours at most, and gone when the PC is switched off. Whoever shares again after a start signs in again. EvolOS only contains the public number of the app, no secret.

**A cell of its own holds the key.** `sharing` has no rights and talks to the chat and the fetcher. The chat never sees the key. The cell sends only what passes the check for views, and nothing twice by itself. If the answer of GitHub is lost, EvolOS says that nobody knows, and the person looks there.

**The fetcher sends to three fixed places and to no other.** Whoever asks names the place and not an address, and only `sharing` is connected to this service. The chat and the library still can only fetch.

**A contribution arrives as an issue and becomes a pull request.** A workflow takes the view out of the issue, checks it with the same code as every entry of the catalog and opens a pull request with the person as the author. What the issue says is only data: no part of it is run as a command, and the job that may write runs no code. A maintainer reads, corrects and merges it.

### Sharing is on at first

Until 2026-12-29, all kinds started with "ask". The maintainer changed that:

> "sharing mit der community ist bei uns grundsätzlich erstmal immer an -ausser es sind private Daten oder so. Abwer wenn es der Community hilft, dann an."

In English: with us, sharing with the community is always on at first, unless it is private data or the like. If it helps the community, it is on.

- **This is the rule for everything that EvolOS shares, also later.** Something new that helps others starts with sharing on. The person can switch it off.
- **Nothing leaves the PC before a first yes.** After each start nobody is signed in, so EvolOS shows the first part and asks. The question says that EvolOS then shares new parts by itself until the PC is switched off.
- **What a person chose before stays.** Only the default is another one.
- **Private data stays out.** Chats, wishes, photos, settings and everything about the PC are never part of it. What an AI wrote freely, such as the notes about an [old device](0068-upcycling.md#what-is-shared), is always shown in full first.
- **The check for private data is simple.** It finds e-mail addresses and phone numbers, but no names and no places. A view with the names of friends in it could be shared without another question. A better check is open.

## Consequences

- EvolOS can send something to the internet for the first time. The [handbook](../../sdk/handbook/topics/privacy.md) says what and when.
- Whoever wants to share needs a GitHub account. Without one, everything else works as before.
- `github.com` has to answer for signing in, and `api.github.com` for sharing. Both are fixed in the network cell.
- The repository needs two things that only its owner can set up. One is the GitHub App: public, device flow on, expiring keys on, the permission to write issues and no other, installed in this repository. The other is the setting "Allow GitHub Actions to create and approve pull requests".
- Everybody can write an issue that looks like one from EvolOS. It costs a short run and at worst a pull request that nobody merges. If somebody floods us, the interaction limits of GitHub help.
- Whoever runs a fork of EvolOS needs an own GitHub App and changes its number and the repository.
- A key in the memory of the PC could be read by a device without an IOMMU, like everything else there. The damage is limited to issues in one repository for some hours.
- A considered alternative was a QR code that opens a prefilled form on the phone. It needs no key at all, but a large view does not fit into it, and "always" would be impossible.
