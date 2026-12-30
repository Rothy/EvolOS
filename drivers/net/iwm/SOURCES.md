# Sources

| Short | Document |
| --- | --- |
| OpenBSD | [`sys/dev/pci/if_iwm.c`, `if_iwmreg.h` and `if_iwmvar.h`](https://github.com/openbsd/src/tree/65596250e06438442ce07bad87e5ba129229607d/sys/dev/pci) at commit `65596250e064`, by Stefan Sperling and others, [ISC](LICENSE-OPENBSD). Parts are from Intel, [BSD-3-Clause](LICENSE-INTEL) |
| FreeBSD | [`sys/dev/iwm`](https://github.com/freebsd/freebsd-src/tree/653f4296fdf38ab5855a1a28ef9a324ae990b570/sys/dev/iwm) at commit `653f4296fdf3`, made from an older version of the driver of OpenBSD, under the same licenses |
| 802.11 | IEEE Std 802.11-2020, for the frames in the air |
| Program | Versions 17 and 29 of the programs for the cards from [`linux-firmware`](https://gitlab.com/kernel-firmware/linux-firmware/-/tree/fe666e9bba6ff276756a8ea02e8fb4393f0f5b2a/intel/iwlwifi) |

Intel has no public data sheet for these cards. No code from Linux was used. What the newer cards do in the same way is in the library [`intel-wifi`](../intel-wifi/SOURCES.md), with its own sources.

A script checked the size and the places in the structures that the driver sends and reads against `if_iwmreg.h`. FreeBSD is no independent source, because its driver comes from the other one. It does show that a second system works with these numbers.

| In the code | Source | Checked against |
| --- | --- | --- |
| Ids in `driver.toml`, `chip.rs` | OpenBSD `iwm_devices`, `iwm_attach` | FreeBSD, also for the revision of the 7265D |
| `registers.rs` | OpenBSD `if_iwmreg.h` | FreeBSD |
| Waking and stopping in `boot.rs` | OpenBSD `iwm_start_hw`, `iwm_apm_init`, `iwm_apm_config`, `iwm_apm_stop`, `iwm_nic_config`, `iwm_stop_device` | FreeBSD |
| Loading in `boot.rs` | OpenBSD `iwm_load_firmware_7000`, `iwm_firmware_load_sect`, `iwm_firmware_load_chunk`, `iwm_start_fw` | FreeBSD |
| Queues in `boot.rs` and `ring.rs` | OpenBSD `iwm_nic_rx_legacy_init`, `iwm_nic_tx_init`, `iwm_post_alive`, `iwm_alloc_rx_ring`, `iwm_rx_addbuf`, `iwm_alloc_tx_ring`, `iwm_update_sched`, `iwm_tx`, `iwm_send_cmd` | FreeBSD |
| `image.rs` | OpenBSD `iwm_read_firmware` | FreeBSD, and the files |
| `about.rs` | OpenBSD `iwm_nvm_init`, `iwm_parse_nvm_data`, `iwm_init_channel_map` | FreeBSD |
| `card.rs`, `commands.rs` | OpenBSD `iwm_run_init_mvm_ucode`, `iwm_send_phy_db_data`, `iwm_init_hw`, `iwm_send_bt_init_conf`, `iwm_rx_pkt` | FreeBSD |
| `scan.rs` | OpenBSD `iwm_lmac_scan`, `iwm_lmac_scan_fill_channels`, `iwm_fill_probe_req_v1` | FreeBSD |
| `station.rs` | OpenBSD `iwm_auth`, `iwm_run`, `iwm_phy_ctxt_cmd`, `iwm_binding_cmd`, `iwm_add_sta_cmd`, `iwm_protect_session`, `iwm_update_quotas`, `iwm_setrates`, `iwm_enable_beacon_filter` | FreeBSD |
| Dropping frames in `station.rs` | FreeBSD `iwm_flush_tx_path` | The version in Program |
| Keys in `station.rs` | OpenBSD `iwm_set_key_v1` | Nothing: FreeBSD encrypts in software |
| `frames.rs` | OpenBSD `iwm_rx_mpdu`, `iwm_tx` | FreeBSD |
| The call in `scan.rs` | 802.11, 9.3.3.9 and 9.4.2 | OpenBSD |

## Numbers in an error message

If the program of the card stops, the message ends with the number of the error. A refused command is named with its group and its number, such as `0/0x18`. Please include them in a [report](../../../CONTRIBUTING.md#ideas-and-questions).

## Different from OpenBSD on purpose

- **Nothing in the card changes for good.** The program and the settings are lost when the power goes. The permanent memory is only read.
- **The first program is loaded once.** It gives the facts about the card and measures the radio in one go.
- **The speeds are told after the access point,** because they belong to it.
- **Frames that wait are dropped with the older form of the command.** OpenBSD sends the one for newer programs.
- **The card opens the frames for everybody as well,** not only those for this PC. OpenBSD does that in software. So this is the first thing to look at if a connection works at first and then finds no address.
- **Beacons still arrive after joining.** From them, the driver knows that the access point is there.
- **Replayed frames are refused by the driver** as well.
- **A card that says it is too hot is stopped.**
- **The settings for delays on the bus and for retries stay as they are.** They are in the PCI configuration, which a driver cell does not have access to.
- **The answer about the country changes no channels.** The driver uses only those that the permanent memory of the card allows, and only listens where that says so.
- **Not used:** interrupts, power saving, joined frames, wide channels, the speeds after 802.11a and g, more than one antenna for sending, and frames for everybody that are only signed.

## Not covered

- The 8260 and the 8265, and the 9000 series with the 9260 and the 9560. They are from the same time, but load their program and receive in another way.
