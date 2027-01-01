# Test EvolOS locally

You do not need a second PC. EvolOS boots in QEMU, a virtual machine, from a virtual USB stick. Real PCs are only needed for what a virtual machine cannot show.

| Level | When | How |
|---|---|---|
| Affected tests | After every change | See [below](#which-tests-to-run) |
| All checks | Once each night, for `main` | GitHub starts them by itself |
| Virtual machine by hand | When the screen or the input changes | `python tools/run.py` |
| Real PC | After larger steps, and for firmware, USB or graphics changes | [USB stick guide](usb-stick.md) |

## What you need

- [Rust](https://rustup.rs). It fetches the version and targets in [`rust-toolchain.toml`](../rust-toolchain.toml) by itself.
- Python 3.11 or newer
- Git. The build fetches the engine for web pages with it.
- QEMU with UEFI firmware. The Windows version already includes it. On Debian and Ubuntu, install `qemu-system-x86`, `qemu-system-arm` and `ovmf`.
- For the website: `python -m pip install -r website/requirements.txt`
- For answers: the language model, once, with `python tools/model.py`. The checks do not need it. [Tested models](../services/model/README.md#tested-models) lists others and how to test one.

The tools find QEMU on the `PATH` or in `C:\Program Files\qemu`. For any other location, set the environment variable `QEMU` to the full path of `qemu-system-x86_64`.

## Which tests to run

All checks together take more than an hour. So nobody runs them for a change, however large it is. Run what it affects, on your PC:

- **The format:** `cargo fmt --all --check`
- **Lints and tests** of the changed packages and of those that use them, on your PC. For the chat on Windows, for example:

  ```text
  python tools/turn.py cargo clippy --release -p evolos-chat --target x86_64-unknown-linux-musl -- -D warnings
  python tools/turn.py cargo test --lib -p evolos-chat --target x86_64-pc-windows-gnu
  ```

- **The scenes in QEMU** that use what you changed, by a part of their name: `python tests/qemu/boot_test.py "builds a driver"`

**Builds take turns.** If you work in several copies of the repository, or several agents do, many builds at the same time slow down the whole PC. With `python tools/turn.py` in front, a command waits until it is next, says which builds run now, and leaves some processors free for you. Two builds run at the same time, but only one of the tools in each copy. With `EVOLOS_TURN_FIRST` set, a build is the next one. That is only for the test agent, because many others wait for its rounds. The tools and tests here do that by themselves when they build. Do not put it in front of a test in QEMU or a program that keeps running, because everybody else would wait for its end.

After a change to the kernel, the boot loader or the protocol between the cells, that is more scenes, but still not all of them. A new version needs the [update test](../tests/qemu/update_test.py) too.

Once each night, GitHub runs all checks for `main` if it has new commits. A mistake in an unexpected place shows the next morning, and it comes before new work. Then repair it with the one test that failed. The next night shows the rest.

The real model takes about an hour. Test it only if the model, its instructions or the list of actions change, on Windows for example with:

```text
cargo test --release --lib -p evolos-model --target x86_64-pc-windows-gnu -- --ignored --test-threads=1
```

## What the checks do

`tools/check.py` runs these steps and stops at the first error. GitHub runs it each night for `main` if it has new commits, in five parts at the same time: `--part boot-1` to `--part boot-3` are the three thirds of the boot test, `--part code` is the lints and the tests that need no virtual PC, and `--part scripts` is the other scripts with the update test. Each part has to stay well below its limit of 60 minutes. If one comes close to it, split it. Neither a push nor a pull request starts it, and nobody can start it by hand. The weekly update of the engine for web pages runs it once more for its own change.

1. **Format and lints** for the kernel, the cells and the firmware for microcontrollers.
2. **Tests on your PC** for everything that needs no hardware: rights and memory of the kernel, USB descriptors, NVMe commands, partitions, the network, the time, saving, keyboard layouts, text layout, the conversation, what a [microcontroller](../embedded/README.md) does and more. Some cells run there as a whole, on a small kernel in memory: [`devices`](../tests/devices), [everything that a new device needs from the cable to its first value, and what a group of devices needs to get to another Wi-Fi](../tests/arriving), and [those that show a screen on another computer and operate it](../tests/session). With `--model`, the real model in `models/MODEL.GGU` has to answer too. The [cell for web pages](../views/page/README.md) has packages of its own and is checked apart from the rest. Its first build takes about ten minutes, and it is only built again when something in it changes. `blitz_test.py` checks that an update finds the right commit of its engine.
3. **Sharing test:** `shared_test.py` gives [`shared.py`](../tools/shared.py) views as EvolOS shares them, and as strangers might write them. Only what has the right form may become an entry of the catalog, and EvolOS has to draw it. It does the same with drivers, which are only read and never run.
4. **Release test:** `release_test.py` signs a small version with a key that it makes for this test only. A key that EvolOS does not know, and a build for tests, must not become a release. `drivers_test.py` does the same with a list of drivers: it says what the folders of the drivers say, never goes back to a smaller number, and its signature counts for nothing else.
5. **Stick test:** `files_test.py` checks what `run.py --keep` keeps, lets `storage` write models into a picture of a stick, cuts the power 40 times and checks with a reader of its own that no other file changed and no room is lost.
6. **Isolation test** in QEMU: `probe_test.py` starts a cell that tries to break out in many ways, with one and with four cores. Only this cell may be harmed. It also drives a device that copies memory for whoever asks. With VT-d, the device must reach only the memory of its driver, also after the driver ended.
7. **Boot test** in QEMU: `boot_test.py` uses EvolOS like a person, with a keyboard, a mouse and a look at the picture on the screen. It chats, crashes cells while they work and switches off. It starts [a chat that hangs](../tests/stuck/src/main.rs) four times: EvolOS has to wait while that works for 20 seconds, start it again three times and then go on without it. The same holds for [one that reads nothing](../tests/flood/src/main.rs). It also uses a PC without a screen by its keyboard alone. It plays a melody through built-in sound, and [looks for gaps](../tests/qemu/sound.py) in the file that QEMU writes. It [plays music](../tests/qemu/music.py) of each format from a second stick and listens to the tones, jumps in it, meets a damaged file, and pulls the stick out in the middle. It also uses a view that the model builds, leaves it and finds it again as it was, also in the menu after a restart. It ends the cell of a view and opens it again, and opens a ready-made one that the model fills in. It pairs with a [device](../tests/qemu/fake_device.py) that runs the code of a real one, and switches it only after a person agrees, and connects something new to one of its pins on its page. It plugs in a second one over USB, pairs it and reaches it over the network. [New devices](../tests/qemu/arriving.py) join the Wi-Fi from a file of keys after one yes, also if that is closed or has an old password. One beside a keyboard must not get it, one with an output has to wait, and no log may have the name or the password. [A group of devices moves](../tests/qemu/device_wifi.py) to another Wi-Fi, one after the other. If the first one is refused, the second must hear nothing, and after a power cut nobody goes on without a person. In Automation, it switches the light of a device with a card, after a no and a yes, and without one once the light is harmless, and it ends Automation in between. It makes a [group](../tests/qemu/groups.py) of a light and a window, hears that the window stays open, and switches the group with one yes. It writes [what shall happen by itself](../tests/qemu/plans.py), and the light goes on at that minute, off after another one, and on when a window opens. It shows only the lamps after one sentence, keeps that view and finds it again after a restart of Automation. It starts kiosk mode with it, cuts the power, and has to find nothing but that view until somebody ends it. Then a [hostile program](../tests/intruder/src/main.rs) takes the place of Automation: it switches nothing, brings up no card and gets no key. With a second computer in the unit, Automation runs there and switches the light of the first one, after a no and a yes on its own screen. It loses its power with the card open, and the first computer takes Automation back. A [part of EvolOS with two tasks](../tests/reporter/src/main.rs) says the same again and again, a person closes one of them, and after a power cut both are there as they were. [Three computers](../tests/qemu/remote.py) in one unit restart each other, also without the first one and while a chat hangs, until one of them chooses never. [One of two computers sees the screen of the other](../tests/qemu/sees.py), after a no and a yes there, and both pictures have to be the same point for point. A person there stops it, also with a chat that hangs, and nothing more may arrive. It also has to work over a slow line and with a computer without a screen. [Somebody else](../tests/qemu/stranger.py) in the network calls a member and gets no answer. The boot test also lets a device use the light of another one, which then switches it directly, and ends that while one of them is away. A stronger model [says the names](../tests/qemu/choose.py) of a song, which plays, of a model, which goes only after a no and a yes, and of a device, which goes the same way. It looks up first how that works. It builds a card game with a mistake, corrects it, and a card is dragged with the mouse. It also [writes a driver](../tests/qemu/fake_driver.py) for a card reader, first with a mistake, and nothing runs before a person agrees. It opens a [camera](../tests/qemu/fake_camera.py), sees its picture change, and the camera has to be off as soon as the person leaves it. For [another one](../tests/qemu/fake_odd_camera.py) that does not follow the standard, the model writes the driver, first with a mistake. For the network, it plays a [router](../tests/qemu/fake_network.py) that sometimes assigns no address, loses the internet or sends broken frames, a [false GitHub](../tests/qemu/fake_github.py) whose certificate EvolOS has to refuse, [time servers](../tests/qemu/fake_time.py) that do not all tell the truth, and a [computer with a stronger model](../tests/qemu/fake_models.py) that breaks off or disappears. A PC with [two network cards](../tests/qemu/two_lines.py) has to use both and go on when one cable is pulled out, and the recorded frames must show that nothing passes from one line to the other. It opens [web pages](../tests/qemu/fake_site.py) and contacts no site before a person agrees, ends the cell of a page while EvolOS goes on, finds the page again after a restart, and compares the commit of Blitz in the running cell with the setting. It allows the scripts of another page, stops an endless loop, ends the cell with a script that wants all memory, and gets the page back without scripts. It [signs in](../tests/qemu/page_login.py) on a page, which fails until it allows cookies, and has to sign in again after a restart. With a file of keys, the passphrase has to be the first question of each start, a wrong one has to be refused, and it has to go on without one. A false Mistral must get neither the key nor the question. For the settings, it cuts the power, damages the newest copy and pulls out the stick. It starts with a chosen model, changes to another one and back while the conversation goes on, and uses the included one if the chosen one is missing, too large or damaged. One PC starts with a clock that is years behind, and one with a processor without random numbers, where EvolOS must not open an encrypted connection. It also reads the list of the hardware from the stick. With two [NVMe disks](../tests/qemu/fake_disks.py), it checks that EvolOS describes them and that not one byte on them changes. Disks, USB and network also have to work on a PC with VT-d, without a single refused attempt, and after a crash of the USB driver. It also [installs](../tests/qemu/large_disks.py) EvolOS on one of two large ones, after a no and a power cut in the middle. Then it starts from there without the stick, with the same settings, and the other disk stays as it was. With two and three PCs in one home, it [starts a unit](../tests/qemu/units.py), changes a device of the first computer from the second one, which says so while the first one is off and nothing can be changed, [restarts](../tests/qemu/remote.py) another computer, [sees its screen](../tests/qemu/sees.py) and [uses its mouse and keyboard](../tests/qemu/operates.py) with nobody there. QEMU has no Wi-Fi card that EvolOS knows. So here it only shows that nothing is missing without one, and the tests of [`wifi`](../services/wifi/), [`iwm`](../drivers/net/iwm/) and [`iwx`](../drivers/net/iwx/) join simulated networks on your PC. No test reaches your real network.
8. **Old devices:** `upcycling_test.py` checks the [folders of old devices](../upcycling/README.md) and refuses wrong ones. `connector2_test.py` reads the file for the Raumfeld Connector 2 in the way of its bootloader and runs its program in QEMU, also with a fault. It needs `qemu-system-arm`.
9. **Update test** in QEMU: `update_test.py` puts a new version onto a virtual stick, cuts the power during its trial, breaks one of its cells and changes one of its files. The old version has to start again each time. It also loads versions from the false GitHub by hand and by itself, with a restart and without one, and with a power cut in between. A false signature, an older version and a changed file must not get in, and with updates turned off nobody is asked. A build for a [test PC](adr/0078-test-channel.md) follows its own channel, also if there is a higher version for people. It loads a driver for a card reader from the signed list, which starts without a restart, still runs without a network and is gone after a person removes it. It does the same for a serial port inside the PC. A changed program, a false signature and an older list are refused. An EvolOS that was installed from such a stick has to start the same version from the disk, and to update itself there. Its builds trust a key that is made on your PC for these tests only.
10. **Website test:** `website_test.py` builds the [website](../website/README.md) with a small wiki of its own. Every link inside it has to lead somewhere, every old device needs its page, and the wiki must not bring code of its own.

The boot test builds a tiny model whose answers are known in advance. No other part of it may take the chat or the display for one that hangs. If it fails, the last picture is in `target/boot-test-failed.png`. Every other computer in the test has a picture beside it.

QEMU is much faster with hardware acceleration. To use it in the tests, set the environment variable `EVOLOS_ACCEL` to `whpx` on Windows (needs the Windows feature *Windows Hypervisor Platform*) or to `kvm` on Linux.

## Use it by hand

`python tools/run.py` builds EvolOS and opens it in a window. The terminal shows the log of the kernel and all cells. QEMU gives EvolOS a network of its own that leads into the internet. If Ollama or LM Studio runs on your PC, write `find models at 10.0.2.2` to use it. To try a [model in the cloud](usb-stick.md#use-a-model-in-the-cloud), put your file of keys into `dist/EVOLOS` after the build. Anything you add is passed on to QEMU, for example `python tools/run.py -m 2048` for less memory.

Each start begins with a new stick. With `python tools/run.py --keep`, settings and devices stay for the next start, in `target/kept`. The key of this EvolOS is there too, without encryption.

### Manage a device

EvolOS manages a microcontroller with [EvolOS Embedded](../embedded/README.md) that is in your home network. On a real PC:

1. Install the firmware from a development PC, see [EvolOS Embedded](../embedded/README.md#try-it). EvolOS itself can install it only on an ESP32-C3, and only [during an analysis](../embedded/README.md#the-helper-for-old-devices).
2. Start EvolOS, connect the PC to the home network by cable and plug in the device over USB.
3. Write `show devices`. The device stands under **Connected by USB**. If EvolOS does not know what it is, select **Find out**.
4. A card shows what the device measures and which Wi-Fi it gets. Select **Use it**. If the Wi-Fi is not in your [file of keys](usb-stick.md#use-a-model-in-the-cloud), type its name and password once. To choose the name of the device yourself, leave the card with **Not now** and select **Pair** in the list.
5. A thermometer asks what it is for. If the device can switch something, its page opens. Unplug it if you like: EvolOS reaches it over the network, and any USB charger can power it.
6. Select **Use these functions**, and allow Observe and Control.
7. Write an order with the name of a function, such as `turn on the garden light`. EvolOS shows the state that the device has measured.
8. Write `show my things` to see all outputs and contacts in one list, and switch one there. EvolOS asks first, unless you said that it is harmless.

With two devices, one can use an output of the other. Allow **Change the setup** for both. Then select **Use something of another device** on the page of the first one. Nothing happens until the first device has a rule for it, which you write [with the tool](../embedded/README.md#devices-that-use-each-other).

Nobody has tried step 8 or two devices together on a real PC yet. The tests check both with fake devices, and EvolOS in QEMU did both with real boards. Your [report](../CONTRIBUTING.md#ideas-and-questions) helps.

The page of the device shows its parts and values, and **Change the setup** connects something new. To end it, remove the device in EvolOS, and EvolOS on the device with `cable owners remove`.

### Pair with a PC

EvolOS in QEMU does not see your USB ports. For it, a tool pairs over the cable:

1. Install the firmware and connect the device to your Wi-Fi, see [EvolOS Embedded](../embedded/README.md#try-it).
2. Start EvolOS once with `python tools/run.py --keep` and turn it off with `shut down`. Now it has a key.
3. Connect the device with a cable and pair it, with your own name and port:

   ```text
   python tools/pair.py Workshop --port COM6
   ```

   For EvolOS on a real stick, add `--stick F:\`. Turn EvolOS off before, because it does not notice the change.
4. Start EvolOS again with `--keep` and write `show devices`.

**Change the setup** needs a device that allows it. One that was paired with an older `pair.py` does not, so pair it once more with the same name.

To see the window without starting EvolOS, for example while working on its look, use [`preview.rs`](../views/chat/examples/preview.rs) for the chat and views that a model builds, [`look.rs`](../views/catalog/examples/look.rs) for views of the catalog, [`look`](../views/made/examples/look/main.rs) for a view in parts that you use with clicks and keys, and [`gallery.rs`](../elements/examples/gallery.rs) for all elements.

## What only a real PC shows

- Differences between firmware vendors, and Secure Boot
- Real USB controllers, keyboards and mice, and above all devices that answer late, wrongly or not at all
- Screen resolution and graphics
- The real speed of the model
- Real network cards and disks. `show hardware` lists yours
- The real speed of a stick

A microcontroller has to be [tried on a real board](../embedded/README.md#try-it) as well.

Green checks therefore do not prove that EvolOS runs on a particular PC. [Hardware reports](../CONTRIBUTING.md#ideas-and-questions) are welcome. Photos from a phone can contain your location, so remove it before you publish them.
