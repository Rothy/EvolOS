# Instructions for coding agents

EvolOS is an early prototype of an independent, AI-centric operating system. [docs/plan.md](docs/plan.md) is the product goal. Most of it is not implemented yet, so never present planned features as existing.

Build and test commands, sign-off and pull request rules are in [CONTRIBUTING.md](CONTRIBUTING.md). They apply to agents too. [docs/testing.md](docs/testing.md) explains how to test locally.

## How to work

1. Check the repository, toolchain and hardware/QEMU assumptions first.
2. Read [docs/architecture.md](docs/architecture.md) for what exists and [docs/adr/](docs/adr/) for why. Follow the phases in the plan, except where a decision changes their order.
3. Work incrementally and test-driven, with clear commit and PR boundaries.
4. Add build, boot and negative tests for each milestone. Record test output and known limits.
5. After every change, run the tests that it affects, on your PC. [docs/testing.md](docs/testing.md#which-tests-to-run) says which tests those are. All checks together run only once each night, on GitHub, for `main`. Never start them yourself, neither there nor with `tools/check.py`, and do not ask for it. Put `python tools/turn.py` in front of `cargo build`, `clippy` and `test`, because [builds take turns](docs/testing.md#which-tests-to-run). Say what you did not run. If the screen or keyboard input changes, also check a screenshot from QEMU. Ask for a test on a real PC only for what QEMU cannot show, and never report real hardware as tested without a report from a person.
6. Never weaken a test to get a green result. Prefer independent verification.
7. Document architecture decisions in `docs/adr/`. Mark open questions as issues or ADRs instead of silently treating them as decided.
8. Put new parts where [CONTRIBUTING.md](CONTRIBUTING.md#where-things-go) says, read the guide in that folder first, and follow its [rules for files](CONTRIBUTING.md#files). Search for an existing driver, ability, element or view, then combine or improve it. Build new only if nothing fits.
9. Everything saved in the repository is in English: code, comments, documentation and texts for users. Only translations and search words may be in other languages. Keep each fact in one place and link to it.
10. Keep the [handbook](sdk/handbook/README.md) current: the AI in EvolOS answers from it. A commit that changes what a person can do, see or write also changes its topic, or adds one. Before you commit, search the topics for what you changed.
11. Texts for users are short, confident and true. Say what EvolOS can do, and build the interface so that it explains itself. They have to be translatable: write whole sentences, never put them together from pieces, and keep them in one place in the file. [ADR 0045](docs/adr/0045-texts-and-origin.md) decides on files for them, which are not built yet, with a context for each text.
12. When something that a person can see works, take a screenshot for the [wiki](https://github.com/Rothy/EvolOS/wiki), best from EvolOS running in QEMU or on a real PC. Say where it ran, and show no private data such as a Wi-Fi name, an address or a key. Add it to the pull request or give it to the person you work for, not to the repository.

## Limits

- Do not use a Linux kernel, a Linux distribution or FreeBSD as the target OS.
- Decouple drivers, model router, store and MCP host through versioned interfaces.
- Do not run unreviewed AI-generated code with kernel rights.
- Give a cell only the rights its task needs. A cell must survive any message from another cell.
- Do not run dangerous shell or network actions without a permission check.
- Do not write a driver from memory. Follow the [rules for drivers](drivers/README.md#rules-for-drivers-written-with-an-ai).
- Do not merge your own work, and open a pull request only if a person asked for it. People decide, see [ADR 0007](docs/adr/0007-use-proposes-people-decide.md). The maintainer decided on 2026-12-29 for the agents they run themselves: finished work whose affected tests passed goes to `main` right away. Since 2026-12-30, a test agent does the last step for them, see [below](#hand-work-to-the-test-agent).
- Do not add proprietary firmware or model weights without proven rights.

## Hand work to the test agent

Only for the agents that the maintainer runs on their own PC. It saves the PC from building and starting the same system many times.

1. Test the changed packages yourself, with `tools/turn.py`. Do not build the whole system and do not start QEMU, unless you cannot find a mistake without it.
2. Commit on your branch, merge the newest `main` into it, and send the session `Zentraler Testagent für EvolOS` a message: the branch and its commit, what changed, what you tested, and which scenes in QEMU it affects.
3. Go on with something else, on a new branch. Do not change the one you handed in.
4. The test agent merges the branches that wait, builds them once and runs the scenes. What passes goes to `main`. What fails comes back to you with the log and the picture, and does not hold up the others.

If no such session runs, do the last step yourself as before.

## With each delivery

Name the exact model that did the work in each commit, as `Co-Authored-By`, for example `Claude Opus 5.6` and not only `Claude Code`.

State what is implemented, what is tested, what is not tested, the risks and the next steps.
