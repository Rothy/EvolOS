# ADR 0078: Real PCs for tests follow a channel of their own

- **Status:** Proposed. The maintainer wants a test channel and real PCs before a machine for builds, and said so on 2026-12-30. How it works is a proposal
- **Date:** 2026-12-31
- **Builds on:** [ADR 0049](0049-updates.md), [ADR 0051](0051-units.md), [ADR 0073](0073-operate-another-evolos.md)

## Context

QEMU shows most mistakes, but no real Wi-Fi card, no real USB port and no real firmware of a PC. So far, somebody has to build EvolOS, copy it onto a stick and carry it to the PC for each test. EvolOS can already load a new version, try it once and go back. A test PC should use the same way, and nobody else may ever get a test version.

## Decision

**A test build differs in two things, and both are fixed when it is built.** `tools/test_channel.py` sets them, and `tools/release.py` refuses to publish a build that has one of them.

| Variable | What it changes |
|---|---|
| `EVOLOS_TEST_UPDATE_KEY` | The build trusts one more key, the one for tests. It still trusts the maintainers, because they sign the [list of drivers](0054-drivers-from-a-signed-list.md) |
| `EVOLOS_TEST_CHANNEL` | It looks for new versions in the release `test`, and not in the latest one |

**People never get a test version.** Their EvolOS does not know the key for tests, and does not look there. The release is a pre-release, so GitHub never calls it the latest one.

**The key for tests lies on the PC of the maintainer,** in `.evolos` in their own folder, and has no passphrase. So an agent can sign a test version without them. Whoever steals it can change our test PCs and nothing else. It is not the key for versions, and no agent needs that one here.

**The number is the time in minutes.** So each test version is newer than the one before. It is also higher than the number of each version for people. A test PC goes back to such a version only if somebody copies it onto the stick.

**There is one place, which is written again each time.** The list goes there last. A PC that looks during an upload can find new files for the old list. It refuses them, because their sums do not fit, and gets them with the next try.

**Upload is a switch of its own.** Without `--upload`, nothing leaves the PC. Everybody can see what is uploaded.

## How a test goes

1. Once: somebody starts the test PC from a stick with a test build, and lets it join the [unit](0051-units.md) of the manager that the tests use.
2. The test agent builds and signs a version and uploads it.
3. The manager tells the test PC to look for a new version, and to restart if it has to.
4. The version is on trial. If it does not work, the old one starts again.
5. The agent looks at the screen of the test PC and uses it [from there](0073-operate-another-evolos.md).

Only step 2 and what the test PC does by itself are built and tested here, in QEMU. Steps 1, 3 and 5 use what EvolOS has already, but nobody has tried them on a real PC.

## Limits

- **A kernel that hangs completely** needs a person who switches the PC off and on.
- **A mistake in the network or in the remote operation** can take away the way to the PC. The next start brings the old version back only while the new one is on trial.
- **The first program on the stick is never updated.** A change there needs a new stick.
- **Only for PCs that are for tests.** A test version can damage what is saved. It must not run where somebody needs their settings, keys or disks.

## Alternatives

- **A server on the PC of the maintainer.** Nothing would be public. But the firewall of Windows has to let it in, and EvolOS would have to trust a certificate of our own.
- **A release for each test version.** No upload could disturb a PC that loads at that moment. But there would be many releases each day, between those for people.
- **The normal releases as drafts.** Only maintainers can load a draft, and a PC has no account.
- **Copying each version onto a stick.** Works without any of this, and stays the way back.
