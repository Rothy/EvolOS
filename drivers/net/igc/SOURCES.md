# Sources

| Short | Document |
| --- | --- |
| FreeBSD | [`sys/dev/igc`](https://github.com/freebsd/freebsd-src/tree/5d9f99143690dcd18e326937769f03514eee2652/sys/dev/igc) at commit `5d9f99143690`, by Intel and Netgate, [BSD-3-Clause](LICENSE-INTEL) |
| I210 | [Intel Ethernet Controller I210 Datasheet](https://cdrdv2-public.intel.com/333016/333016%20-%20I210_Datasheet_v_3_7.pdf), revision 3.7 |
| I225 | [Intel Ethernet Controller I225 Specification Update](https://cdrdv2-public.intel.com/621661/621661-Intel%C2%AE%20Ethernet%20Controller%20I225-Public%20External%20Specification%20Update-v1.2.pdf), revision 1.2 |

**Intel has not published the registers of the I225 and I226.** Their data sheet needs an agreement with Intel, so we did not use it. The I210 is an older card of the same line with 1 gigabit, and its data sheet is public. What it shares with these cards has two sources. What is new in them comes from FreeBSD alone, and the table says so. No code from Linux was used.

| In the code | Source | Checked against |
| --- | --- | --- |
| Ids in `driver.toml` | FreeBSD `igc_hw.h`, `igc_vendor_info_array` in `if_igc.c` | |
| Offsets in `registers.rs` | FreeBSD `igc_regs.h` | I210, 8.1.3. It has `EECD` at another place |
| Bits in `registers.rs` | FreeBSD `igc_defines.h`, `igc_phy.h` | I210, 8.2, 8.7, 8.10.1, 8.10.12, 8.12.1, 8.22.5 and 8.27.2 |
| `status::SPEED_2500` | FreeBSD `igc_defines.h` | Only FreeBSD |
| `BUFFERS`, `RECEIVE_QUEUE`, `SEND_QUEUE` | FreeBSD `igc_base.h`, `if_igc.h` | I210, 8.10.2, 8.10.9 and 8.12.15 |
| `ADVANCED` for the [shared rings](../e1000e/src/ring.rs) | FreeBSD `igc_base.h`, `igc_defines.h`, `igc_txrx.c` | I210, 7.1.4 and 7.2.2 |
| `reset` in `registers.rs` | FreeBSD `igc_reset_hw_i225`, `igc_disable_pcie_master_generic` | I210, 4.3 and 5.2.3.3 |
| `stop_queue` and `start_queue` | FreeBSD `igc_rx_fifo_flush_base`, `igc_initialize_receive_unit` | I210, 4.5.9.2 and 4.5.10.1 |
| Sharing the PHY with the firmware | FreeBSD `igc_acquire_swfw_sync_i225`, `igc_get_hw_semaphore_i225` | I210, 4.6.1 |
| `transfer` in `phy.rs` | FreeBSD `igc_read_phy_reg_mdic`, `igc_write_phy_reg_mdic` | I210, 8.2.4 |
| `reset` in `phy.rs` | FreeBSD `igc_phy_hw_reset_generic` | I210, 4.3 and 8.27.2 |
| `negotiate` in `phy.rs` | FreeBSD `igc_phy_setup_autoneg` | I210, 8.27 |
| `offer_2_5_gigabits` in `phy.rs` | FreeBSD `igc_phy_setup_autoneg`, `__igc_access_xmdio_reg` | Only FreeBSD |
| `Card::start` | FreeBSD `igc_init_hw_base`, `igc_setup_copper_link_i225`, `igc_initialize_transmit_unit`, `igc_initialize_receive_unit` | I210, 4.5 |
| `WIDE_GAP` in `card.rs` | FreeBSD `igc_apply_i225_ipg_workaround` | I225, erratum 2.1 |

The simulated card in `fake.rs` follows the I210 data sheet, and FreeBSD only where the I210 has no counterpart.

## Numbers in an error message

If a card does not start, the network view ends its message with four numbers in brackets: `STATUS`, `CTRL_EXT`, `FWSM` and `SW_FW_SYNC`. Please include them in a [report](../../../CONTRIBUTING.md#ideas-and-questions).

## Different from FreeBSD on purpose

- **A wider gap between frames at 2.5 gigabits for every card.** The first I225 lose frames that follow each other too closely. FreeBSD widens the gap only when it runs on such a card. We always do, because one of them may be at the other end of the cable. It costs about 0.2 percent of the speed.
- **The first I225 can still lose frames that others send too closely.** Intel recommends 1 gigabit for them. A driver cell does not see the revision of its card, so it cannot do that by itself. Limit the speed at the other end of the cable if this happens. Revision 2 and later are not affected.
- **The permanent memory is never written,** and its checksum is not checked. The card loads its settings and its address from there by itself.
- **A software lock on the PHY that is left over is removed.** No other software uses the card.
- **The queues are switched off before they get their rings,** as the I210 data sheet asks for. FreeBSD does it only when the firmware receives frames as well.
- **The card reports each received frame at once.** FreeBSD lets it collect four, but this driver asks for frames and does not wait for an interrupt.
- **Every PHY that answers is accepted.** FreeBSD compares its id with a list.
- **Not used:** interrupts, checksums that the card computes, flow control, energy efficient Ethernet, the settings for delays while the PC saves power, and more than one queue.

FreeBSD also names `125f` and `15fd`. These are cards with an empty permanent memory. They have no address of their own, so they are not in `driver.toml`.
