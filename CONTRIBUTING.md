# Contributing

Thank you for helping. EvolOS is at a very early stage, so ideas and criticism are as useful as code. English and German are both welcome.

## Ideas and questions

Open an issue. Describe the problem first, then your suggestion. For hardware reports, include the device, what you saw on the screen and, if possible, a photo without serial numbers.

## Code

1. For larger changes, open an issue first so that nobody builds the same thing twice.
2. Keep changes small and add a test for new behavior.
3. Before submitting, run:

   ```text
   cargo fmt --check
   cargo clippy --release --locked -- -D warnings
   python tests/qemu/boot_test.py
   ```

   [Test EvolOS locally](docs/testing.md) explains the boot test and when a real PC is needed.

4. AI-generated code is welcome if you understand it, have tested it and say so in the pull request.

## License and sign-off

Your contribution is licensed under the terms in [LICENSING.md](LICENSING.md). You keep your copyright.

Sign off each commit with `git commit -s`. This confirms the [Developer Certificate of Origin](https://developercertificate.org/): you have the right to submit the work under this license. The name and email address in your commits are public. GitHub offers a private `noreply` address in your email settings.

## Security

Please do not publish exploitable vulnerabilities in an issue. Use **Report a vulnerability** in the repository's Security tab. EvolOS is a prototype and must not be used to protect real data.
