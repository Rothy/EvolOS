# Sources

| Short | Document |
| --- | --- |
| FreeBSD | [`sys/dev/sound/pci/hda`](https://github.com/freebsd/freebsd-src/tree/653f4296fdf38ab5855a1a28ef9a324ae990b570/sys/dev/sound/pci/hda) at commit `653f4296fdf3`, BSD-2-Clause |
| OpenBSD | [`azalia.c`](https://github.com/openbsd/src/blob/65596250e06438442ce07bad87e5ba129229607d/sys/dev/pci/azalia.c), `azalia.h` and `azalia_codec.c` at commit `65596250e064`, BSD. It comes from NetBSD and is independent of FreeBSD |

The document behind both is the High Definition Audio Specification of Intel, revision 1.0a. Its file could not be loaded when the driver was written, so every number was compared in both sources instead. No code from Linux was used.

| In the code | Source | Checked against |
| --- | --- | --- |
| Class in `driver.toml` | FreeBSD `hdac_probe` | OpenBSD `azalia_pci_match` |
| Registers of the controller, of the rings and of the streams in `registers.rs` | FreeBSD `hdac_reg.h` | OpenBSD `azalia.h` |
| Verbs, parameters and their bits in `registers.rs` and `codec.rs` | FreeBSD `hda_reg.h` | OpenBSD `azalia.h` |
| `reset` in `controller.rs` | FreeBSD `hdac_reset` | OpenBSD `azalia_reset` |
| `start_rings` in `controller.rs` | FreeBSD `hdac_corb_init`, `hdac_rirb_init` | OpenBSD `azalia_init_corb`, `azalia_init_rirb` |
| `send` in `controller.rs` | FreeBSD `hdac_send_command` | OpenBSD `azalia_rirb_intr` |
| `prepare` in `controller.rs` | FreeBSD `hdac_stream_reset`, `hdac_stream_start` | OpenBSD `azalia_stream_reset`, `azalia_stream_start` |
| `read_inputs` in `codec.rs` | FreeBSD `hdaa_widget_connection_parse` | OpenBSD `azalia_widget_init_connection` |
| Which pin is an outlet, in `codec.rs` | FreeBSD `hdaa_audio_as_parse` | OpenBSD `azalia_widget_init_pin` |
| `open_widget` and `open_pin` in `output.rs` | FreeBSD `hdaa_audio_ctl_amp_set_internal`, `hdaa_audio_commit`, `hdaa_audio_setup` | OpenBSD `azalia_codec_connect_stream` |
| `feel_plugs` in `output.rs` | FreeBSD `hdaa_presence_handler`, `hdaa_hpredir_handler` | |

## What it changes

It sets the power state, the inputs, the volumes and the pins of the codec to play. All of it is gone with the power. It never makes anything louder than 0 dB in the codec, and it never touches the pins for voltages of microphones, the firmware of a codec or the numbers that a maker wrote into it.

## Tried on a real device

| Device | What a person saw |
| --- | --- |
| `8086:a2f0`, Intel 200 series | [Another program](https://github.com/Rothy/EvolOS/pull/88) works there, says the person who built it in the workshop of EvolOS and shared it. It plays a test tone in the same format, `0x0011`. This driver itself was not tried there yet, so it stays `untested` |

## Different from both on purpose

- **One command at a time.** Slower at the start, and an answer always belongs to its question.
- **No interrupts.** The driver looks at the position of the device about every five milliseconds.
- **All outlets play the same,** because EvolOS has one mix for the PC. Speakers rest while headphones are plugged in.
- **The sound leaves the caches of the processor at once.** Some controllers read past them. FreeBSD takes memory without a cache instead, and OpenBSD changes the configuration of the PCI device, in a way that differs by maker.
- **No list of special cases for single models.** A PC that needs one stays silent, or a socket does. Please [report](../../../CONTRIBUTING.md#ideas-and-questions) it with the line `sound` from the log.
- **Not used:** microphones, digital outputs and screens.
