# Publish a version

For maintainers. A PC takes a new version only with the signature of a key it knows, see [ADR 0049](adr/0049-updates.md). You sign on your own PC, and no private key goes to GitHub.

## Once: your key

1. Make a key that you use only for EvolOS. `ssh-keygen` asks for a passphrase. Choose a long one that you use nowhere else.

   ```
   ssh-keygen -t ed25519 -C "EvolOS updates" -f "$HOME/.ssh/evolos-updates"
   ```

2. Copy the one line from `evolos-updates.pub` to the end of [`update-keys.pub`](../services/manager/update-keys.pub) and commit it. The file without an ending is the private key. It stays on your PC.
3. Keep a copy of the private key offline, for example on a USB stick in a drawer. Without it, everybody has to copy the next version by hand.
4. Build EvolOS and copy it onto your sticks once more. From then on, they trust your key and get updates.

## Each time

1. Raise `number` and `version` in [`release.toml`](../release.toml), run all checks and commit. A PC takes only a version with a higher number than its own.
2. Build, sign and upload it as a draft that only maintainers see. `ssh-keygen` asks for your passphrase, and the program never sees it.

   ```
   python tools/release.py "$HOME/.ssh/evolos-updates" --draft
   ```

   Without `--draft`, nothing leaves your PC, and the signed files are in `target/publish`.
3. Try the version on a real PC: copy the folders `EFI` and `EVOLOS` from the zip file onto a stick.
4. Publish the draft on GitHub as the latest release. Only then other PCs find it.
