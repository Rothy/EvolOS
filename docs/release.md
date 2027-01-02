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

1. Raise `number` and `version` in [`release.toml`](../release.toml), run the [tests that the changes affect](testing.md#which-tests-to-run) and the update test, and commit. A PC takes only a version with a higher number than its own.
2. Build, sign and upload it as a draft that only maintainers see. `ssh-keygen` asks for your passphrase, and the program never sees it.

   ```
   python tools/release.py "$HOME/.ssh/evolos-updates" --draft
   ```

   The build also collects the [license texts](../LICENSING.md#work-of-others) of all packages. It ends with the name of a package that has none, and says where to put the text.

   Without `--draft`, nothing leaves your PC, and the signed files are in `target/publish`. If `ssh-agent` holds your key, nobody has to enter the passphrase. Load the key for a few hours only, for example with `ssh-add -t 4h`.
3. Try the version on a real PC: copy the folders `EFI` and `EVOLOS` from the zip file onto a stick.
4. Publish the draft on GitHub as the latest release. Only then other PCs find it.

## For test PCs

Our own test PCs follow a [channel of their own](adr/0078-test-channel.md). This builds a version for them and signs it with a key that only they trust. It makes that key the first time.

```
python tools/test_channel.py
```

The signed files are in `target/publish-test`. Copy the contents of the zip file onto the stick of a new test PC once. With `--upload`, the files go to the release `test` on GitHub, where everybody can see them. Before the first time, make this release there as a pre-release.

## Drivers

Shared drivers are not part of a version. EvolOS loads them from a signed list when a person asks for it, see [ADR 0054](adr/0054-drivers-from-a-signed-list.md). Your key for versions signs the list too, but a signature counts only for one of both.

1. Merge the drivers into `drivers/usb` or `drivers/pci`. Read one for PCI with special care: without VT-d, a wrong address [reaches all memory](adr/0069-drivers-for-pci-without-vt-d.md#what-nothing-can-check). A changed program needs a higher `version` in its `driver.toml`, and EvolOS then offers it to people who have the old one.
2. Raise `number` under `[drivers]` in [`release.toml`](../release.toml) and commit it.
3. Sign and upload the list and the programs:

   ```
   python tools/drivers.py "$HOME/.ssh/evolos-updates" --upload
   ```

   Without `--upload`, nothing leaves your PC, and the signed files are in `target/publish-drivers`.
4. The first time, this makes a draft of the release `drivers`. Look at it and publish it as a pre-release, so that it never counts as the latest version of EvolOS. **From the second time on, everybody gets the new list at once.** Run the tool without `--upload` first and read the list that it shows. This release must stay changeable, so do not turn on immutable releases on GitHub.

To take a driver back, remove its folder, raise the number and upload again. PCs that already have the driver keep it until the person removes it.
