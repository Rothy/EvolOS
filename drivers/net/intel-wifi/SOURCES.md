# Sources

This library holds what the drivers [`iwx`](../iwx/SOURCES.md) and [`iwm`](../iwm/SOURCES.md) have in common. The documents are the same as there.

| Short | Document |
| --- | --- |
| New | [`if_iwx.c` and `if_iwxreg.h`](https://github.com/openbsd/src/tree/65596250e06438442ce07bad87e5ba129229607d/sys/dev/pci) of OpenBSD, by Stefan Sperling and others, [ISC](LICENSE-OPENBSD). Parts are from Intel, [BSD-3-Clause](LICENSE-INTEL) |
| Old | [`if_iwm.c` and `if_iwmreg.h`](https://github.com/openbsd/src/tree/65596250e06438442ce07bad87e5ba129229607d/sys/dev/pci) of OpenBSD, the same authors and licenses |
| 802.11 | IEEE Std 802.11-2020, for the frames in the air |

A script compared the constants and structures of both drivers. Only what is the same in both is here. The one exception are two numbers in the description of a connection, which the older cards want to have and the newer ones ignore (`describe_mac`).

| In the code | New | Old |
| --- | --- | --- |
| `registers.rs`, `hardware.rs` | `if_iwxreg.h`, `iwx_nic_lock`, `iwx_read_prph`, `iwx_write_prph` | the same with `iwm` |
| `wake.rs` | `iwx_prepare_card_hw`, `iwx_set_hw_ready`, `iwx_apm_init`, `iwx_apm_stop`, `iwx_check_rfkill` | the same with `iwm` |
| `image.rs` | `iwx_read_firmware` | `iwm_read_firmware` |
| `ring.rs`, `exchange.rs` | `iwx_rx_pkt`, `iwx_send_cmd`, `iwx_nic_error` | the same with `iwm` |
| `commands.rs` | `if_iwxreg.h`, `iwx_send_update_mcc_cmd` | the same with `iwm` |
| `frames.rs` | 802.11, 9.2 to 9.4 and 12.5.3. `iwx_rx_hwdecrypt`, `iwx_ccmp_decap`, `iwx_rxmq_get_signal_strength` | `iwm_rx_hwdecrypt`, `iwm_ccmp_decap`, `iwm_get_signal_strength` |
| `station.rs` | `iwx_mac_ctxt_cmd_common`, `iwx_mac_ctxt_cmd_fill_sta`, `iwx_ack_rates`, `iwx_fill_sf_command`, `iwx_power_build_cmd`, `iwx_allow_mcast` | the same with `iwm` |
