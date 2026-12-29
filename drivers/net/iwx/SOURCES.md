# Sources

| Short | Document |
| --- | --- |
| OpenBSD | [`sys/dev/pci/if_iwx.c`, `if_iwxreg.h` and `if_iwxvar.h`](https://github.com/openbsd/src/tree/65596250e06438442ce07bad87e5ba129229607d/sys/dev/pci) at commit `65596250e064`, by Stefan Sperling and others, [ISC](LICENSE-OPENBSD). Parts are from Intel, [BSD-3-Clause](LICENSE-INTEL) |
| FreeBSD | [`sys/dev/iwx`](https://github.com/freebsd/freebsd-src/tree/653f4296fdf38ab5855a1a28ef9a324ae990b570/sys/dev/iwx) at commit `653f4296fdf3`, made from an older version of the driver of OpenBSD, under the same licenses |
| 802.11 | IEEE Std 802.11-2020, for the frames in the air |
| Program | Version 77 of the programs for the cards from [`linux-firmware`](https://gitlab.com/kernel-firmware/linux-firmware/-/tree/fe666e9bba6ff276756a8ea02e8fb4393f0f5b2a/intel/iwlwifi). Each says which version of each command it understands |

Intel has no public data sheet for these cards. No code from Linux was used.

A script compared all constants and structures that both drivers define. They are the same, apart from two structures, of which we use only what is the same in both. FreeBSD is no independent source, because its driver comes from the other one. It does show that a second system works with these numbers.

| In the code | Source | Checked against |
| --- | --- | --- |
| Ids in `driver.toml`, `chip.rs` | OpenBSD `iwx_devices`, `iwx_dev_info_table`, `iwx_find_device_cfg`, `iwx_attach` | FreeBSD |
| `registers.rs` | OpenBSD `if_iwxreg.h` | FreeBSD |
| Waking and stopping in `boot.rs` | OpenBSD `iwx_prepare_card_hw`, `iwx_start_hw`, `iwx_apm_init`, `iwx_apm_stop`, `iwx_force_power_gating`, `iwx_stop_device` | FreeBSD |
| Loading in `boot.rs` | OpenBSD `iwx_ctxt_info_init`, `iwx_ctxt_info_gen3_init`, `iwx_ctxt_info_gen3_set_pnvm`, `iwx_set_ltr` | FreeBSD |
| `image.rs` | OpenBSD `iwx_read_firmware`, `iwx_pnvm_parse`, `iwx_pnvm_handle_section` | FreeBSD, and the files |
| `card.rs` | OpenBSD `iwx_send_cmd`, `iwx_rx_pkt`, `iwx_run_init_mvm_ucode`, `iwx_nvm_get`, `iwx_set_mac_addr_from_csr`, `iwx_nic_error` | FreeBSD |
| `commands.rs` | OpenBSD `iwx_init_hw`, `iwx_send_bt_init_conf`, `iwx_send_soc_conf`, `iwx_send_update_mcc_cmd` | FreeBSD, and the versions in Program |
| `ring.rs` | OpenBSD `iwx_alloc_rx_ring`, `iwx_update_rx_desc`, `iwx_alloc_tx_ring`, `iwx_tx_update_byte_tbl`, `iwx_tx` | FreeBSD |
| `scan.rs` | OpenBSD `iwx_umac_scan_v14`, `iwx_scan_umac_dwell_v10`, `iwx_umac_scan_fill_channels`, `iwx_fill_probe_req` | FreeBSD |
| `station.rs` | OpenBSD `iwx_auth`, `iwx_run`, `iwx_mac_ctxt_cmd`, `iwx_phy_ctxt_cmd`, `iwx_add_sta_cmd`, `iwx_enable_txq`, `iwx_rs_init_v3`, `iwx_sf_config`, `iwx_flush_sta`, `iwx_enable_beacon_filter` | FreeBSD |
| Keys in `station.rs` | OpenBSD `iwx_mld_set_sta_key_cmd` | Only the version in Program. FreeBSD uses an older command |
| Notes of the card in `frames.rs` | OpenBSD `iwx_rx_mpdu_mq`, `iwx_rx_hwdecrypt`, `iwx_ccmp_decap`, `iwx_rxmq_get_signal_strength` | FreeBSD |
| Frames in `frames.rs` and `scan.rs` | 802.11, 9.2 to 9.4 and 12.5.3 | OpenBSD |

## Numbers in an error message

If the program of the card stops, the message ends with the number of the error. A refused command is named with its group and its number, such as `0/0x18`. Please include them in a [report](../../../CONTRIBUTING.md#ideas-and-questions).

## Different from OpenBSD on purpose

- **Nothing in the card changes for good.** The program and the settings are lost when the power goes. The permanent memory is only read, by the program itself.
- **The time that a chipset needs to wake up reaches the card.** OpenBSD masks the shifted value so that it is always 0.
- **Beacons still arrive after joining.** From them, the driver knows that the access point is there.
- **Replayed frames are refused twice,** by the card and by the driver.
- **A card that says it is too hot is stopped.** OpenBSD only notes it.
- **The settings for delays on the bus and for retries stay as they are.** They are in the PCI configuration, which a driver cell does not have access to.
- **Not used:** interrupts, power saving, joined frames, wide channels, the speeds after 802.11a and g, and the band at 6 GHz.

## Not covered

- Cards with a radio for Wi-Fi 5 in the same chipsets, such as the 9560, and the AX411.
- The cards for Wi-Fi 7, such as the BE200. They start in another way.
- A card with the id 2725 that is built into the chipset. OpenBSD recognizes it by a number that a driver cell does not see.
