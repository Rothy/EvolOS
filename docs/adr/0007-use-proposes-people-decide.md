# ADR 0007: Use proposes, people decide

- **Status:** Accepted
- **Date:** 2026-12-23

## Context

If the AI can write a missing driver, element or ability, then using EvolOS develops it further. Everybody gets what somebody else needed first. How far can this go without a person?

- **It works in part.** In a game, an agent that [collects its own skills](https://arxiv.org/abs/2305.16291) got much further than one without.
- **Unchecked, quality drops.** In [SkillsBench](https://arxiv.org/html/2602.12670v4), skills chosen by people improved results by 16.6 points on average. Skills that models wrote for themselves made them worse.
- **Passing tests is not enough.** Maintainers would [reject about half](https://metr.org/notes/2026-03-10-many-swe-bench-passing-prs-would-not-be-merged-into-main/) of the AI changes that pass them.
- **Open doors get abused.** In one check, 341 of 2,857 shared skills for AI agents were [malicious](https://arxiv.org/html/2604.06550v1).
- **Drivers can destroy hardware.** In 2008, a stray write [ruined network cards](https://lwn.net/Articles/304105/) for good.

## Decision

Use finds the need, writes the proposal and tests it. A person decides what everybody gets. The path is the same for views, elements, abilities and drivers:

1. **Search** for something that exists, then combine or improve it.
2. **Build** on the device or on a stronger computer the user has approved, without network access and with a list of the rights it needs.
3. **Test** in a cell that is thrown away, with made-up data. Some of the tests must not come from the model that wrote the code.
4. **Use** it on this PC, marked as new and not reviewed.
5. **Offer to share.** This is off until the user agrees, and it shows exactly what would leave the PC.
6. **Rebuild and check** on independent computers, and look for duplicates.
7. **Review by a person.** More rights always need a new review.
8. **Release** in steps, signed, with a way back.

Views are data and can pass with a lighter review. Drivers get the strictest one, with the rules in [drivers/README.md](../../drivers/README.md).

**These never leave the PC on this path:** chats, files, pictures of the screen, real test data, memory contents, secrets, names, paths, serial numbers and raw logs.

## Consequences

- An AI never merges its own work. It opens a pull request in the name of a person who answers for it.
- The work moves from writing to reviewing, and reviewing becomes the bottleneck. Small parts with contracts and tests keep it manageable.
- Nothing of this runs inside EvolOS yet. It needs network, storage and a stronger model. Until then, coding agents on a development PC can follow the same path.
