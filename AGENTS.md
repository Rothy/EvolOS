# Instructions for coding agents

EvolOS is an early prototype of an independent, AI-native operating system. [docs/plan.md](docs/plan.md) is the product goal. Most of it is not implemented yet, so never present planned features as existing.

Build and test commands, sign-off and pull request rules are in [CONTRIBUTING.md](CONTRIBUTING.md). They apply to agents too. [docs/testing.md](docs/testing.md) explains how to test locally.

## How to work

1. Check the repository, toolchain and hardware/QEMU assumptions first.
2. Follow the phases in the plan, starting with phase 0 and phase 1. Do not add features from later phases before the boot path is stable.
3. Work incrementally and test-driven, with clear commit and PR boundaries.
4. Add build, boot and negative tests for each milestone. Record test output and known limits.
5. Run the boot test yourself after every change. If the screen or keyboard input changes, also check a screenshot from QEMU. Ask for a test on a real PC only for what QEMU cannot show, and never report real hardware as tested without a report from a person.
6. Never weaken a test to get a green result. Prefer independent verification.
7. Document architecture decisions in `docs/adr/`. Mark open questions as issues or ADRs instead of silently treating them as decided.
8. Write code, comments, documentation and interface text in English. Keep each fact in one place and link to it.

## Limits

- Do not use a Linux kernel, a Linux distribution or FreeBSD as the target OS.
- Decouple drivers, model router, store and MCP host through versioned interfaces.
- Do not run unreviewed AI-generated code with kernel rights.
- Do not run dangerous shell or network actions without a permission check.
- Do not add proprietary firmware or model weights without proven rights.

## With each delivery

State what is implemented, what is tested, what is not tested, the risks and the next steps.
