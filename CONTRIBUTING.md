# Contributing

Thank you for helping. EvolOS is at a very early stage, so ideas and criticism are as useful as code. English and German are both welcome.

## Ideas and questions

Ask questions and share ideas in the [discussions](https://github.com/Rothy/EvolOS/discussions). For a fault or a clear suggestion, open an issue. Describe the problem first, then your suggestion. We treat each other as our [code of conduct](CODE_OF_CONDUCT.md) says. For hardware reports, attach the [list of your hardware](docs/usb-stick.md#see-your-hardware) and tell us what you saw on the screen and, if possible, a photo without serial numbers.

## Where things go

Every part has its own folder, so many people can work at the same time.

| Folder | Content |
|---|---|
| [`drivers/`](drivers) | One folder per driver, sorted by function |
| [`abilities/`](abilities) | What EvolOS can do, sorted by subject |
| [`elements/`](elements) | How things are shown, and the style of the computer |
| [`views/`](views) | What you see for a task. The chat is the first. A [ready-made view](views/catalog/README.md) needs no programming |
| [`services/`](services) | What always runs, such as the manager, display, network, storage and model |
| [`sdk/`](sdk) | What a cell needs to talk to the kernel and to other cells |
| [`embedded/`](embedded) | EvolOS Embedded, the firmware for microcontrollers |
| [`upcycling/`](upcycling) | Old devices: what is inside, what is possible and what somebody tried |
| [`website/`](website) | Builds evolos.org from this repository and the wiki |
| [`start/`](start), [`boot/`](boot), [`kernel/`](kernel), [`kernel-api/`](kernel-api) | The core. Please open an issue before you change it |
| [`tests/`](tests), [`tools/`](tools), [`docs/`](docs) | Tests in QEMU, build and checks, documentation |
| [`vendor/`](vendor) | Work of others |

`drivers`, `abilities`, `elements` and `views` have a short guide inside.

### Files

1. A file has one task and is named after it in one plain word: `conversation.rs`, not `utils.rs` or `helpers.rs`. Its first line says what it does.
2. What is drawn is in `view.rs`, apart from what the program knows and does.
3. Split a file when it gets a second task, and check for one when its code without tests grows beyond 800 lines. Split by task, not by length.
4. The parts of `app.rs` are in the folder `app`, such as `app/input.rs`. There is no `mod.rs`.
5. Tests are at the end of the file they test, or in `app/tests.rs` if they are longer than the code or if other parts use them too.
6. A split is a commit of its own and changes nothing else.

## Code

1. For larger changes, open an issue first so that nobody builds the same thing twice.
2. Keep changes small and add a test for new behavior. If people can do or see something new, add it to the [handbook](sdk/handbook/README.md), so the AI can explain it.
3. Before submitting, run the [tests that your change affects](docs/testing.md#which-tests-to-run) on your PC, and name them in the pull request. GitHub runs all checks once each night for `main`, not for a pull request. [Test EvolOS locally](docs/testing.md) also explains what you need and when a real PC is needed.

4. AI-generated code is welcome if you understand it, have tested it and say so in the pull request. Such a pull request is always opened by a person who answers for it. [Drivers](drivers/README.md#rules-for-drivers-written-with-an-ai) have extra rules.

## Shared from EvolOS

A view that EvolOS built for somebody can be shared without any of this. That person signs in at GitHub, confirms the sign-off below and is the author of the commit. A [workflow](.github/workflows/shared.yml) opens the pull request. The maintainer who merges it has checked it and answers for that.

The same is true for a [driver](drivers/README.md#a-driver-shared-from-evolos) that somebody built with EvolOS.

## License and sign-off

Your contribution is licensed under the terms in [LICENSING.md](LICENSING.md). You keep your copyright.

Sign off each commit with `git commit -s`. This confirms the [Developer Certificate of Origin](https://developercertificate.org/): you have the right to submit the work under this license. The name and email address in your commits are public. GitHub offers a private `noreply` address in your email settings.

## New versions

A maintainer signs each version on their own PC. [Publish a version](docs/release.md) says how.

## Security

Please report vulnerabilities privately. [SECURITY.md](SECURITY.md) says how.
