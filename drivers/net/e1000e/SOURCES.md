# Sources

| Short | Document |
| --- | --- |
| FreeBSD | [`sys/dev/e1000`](https://github.com/freebsd/freebsd-src/tree/5fafd63b475cfd8a3558e7e403ad0ac0fbfec236/sys/dev/e1000) at commit `5fafd63b475c`, by Intel, [BSD-3-Clause](LICENSE-INTEL) |
| 82574 | [Intel 82574 GbE Controller Family Datasheet](https://docs.rs-online.com/96e8/0900766b81384733.pdf), revision 2.5 |
| I219 | [Intel Ethernet Connection I219 Datasheet](https://cdrdv2-public.intel.com/612523/ethernet-connection-i219-datasheet.pdf), revision 2.02 |
| PCH | [Intel 200 Series Chipset Family Platform Controller Hub Datasheet, Volume 2](https://cdrdv2-public.intel.com/335193/200-series-chipset-pch-datasheet-vol-2.pdf) |

The data sheets describe the registers, but not the whole start of a chipset card. That sequence comes from the FreeBSD driver. No code from Linux was used.

| In the code | Source | Checked against |
| --- | --- | --- |
| Ids in `driver.toml`, families in `lib.rs` | FreeBSD `e1000_hw.h`, `e1000_set_mac_type` in `e1000_api.c` | |
| Offsets in `registers.rs` | FreeBSD `e1000_regs.h` | 82574, 10.2. PCH, 9.2 |
| Bits in `registers.rs` | FreeBSD `e1000_defines.h`, `e1000_ich8lan.h` | 82574, 10.2. PCH, 9.2 |
| Transfer and pages in `phy.rs` | FreeBSD `e1000_read_phy_reg_mdic`, `e1000_read_phy_reg_hv` | PCH, 9.2. I219, 9.3 |
| Registers in `phy.rs` | FreeBSD `e1000_ich8lan.h`, `e1000_phy.h`, `e1000_defines.h` | I219, 9.5 |
| Sharing the PHY with the firmware | FreeBSD `e1000_acquire_swflag_ich8lan` | PCH, 9.2 |
| `i82574.rs` | FreeBSD `e1000_reset_hw_82571`, `e1000_initialize_hw_bits_82571`, `e1000_init_hw_82571` | 82574, 4.6 |
| `reset` in `chipset.rs` | FreeBSD `e1000_reset_hw_ich8lan`, `e1000_init_phy_workarounds_pchlan`, `e1000_disable_ulp_lpt_lp`, `e1000_phy_is_accessible_pchlan`, `e1000_toggle_lanphypc_pch_lpt`, `e1000_post_phy_reset_ich8lan`, `e1000_oem_bits_config_ich8lan` | |
| `set_up` in `chipset.rs` | FreeBSD `e1000_initialize_hw_bits_ich8lan`, `e1000_init_hw_ich8lan`, `e1000_copper_link_setup_82577` | |
| `limit_requests` in `chipset.rs` | FreeBSD `em_initialize_transmit_unit`, which names the I218/I219 Specification Update, 1.5.4.5 | |
| `adapt` in `chipset.rs` | FreeBSD `e1000_check_for_copper_link_ich8lan`, `e1000_set_eee_pchlan` | |
| `Card::start` | FreeBSD `em_initialize_transmit_unit`, `em_initialize_receive_unit` | 82574, 4.6 |
| `Receiving` in `ring.rs` | FreeBSD `e1000_hw.h`, `em_txrx.c` | 82574, 7.1.4 and 7.1.8 |
| `Sending` in `ring.rs` | FreeBSD `e1000_hw.h`, `em_txrx.c` | 82574, 7.2.4 and 7.2.10.1 |

## Numbers in an error message

If a card does not start, the network view ends its message with four numbers in brackets: `STATUS`, `CTRL_EXT`, `FWSM` and `EXTCNF_CTRL`. Please include them in a [report](../../../CONTRIBUTING.md#ideas-and-questions).

## Different from FreeBSD on purpose

- **Clocks and bias currents stay as they are.** This includes the power state K1, which stops a clock. FreeBSD changes them in `I217_PLL_CLOCK_GATE_REG`, `HV_PM_CTRL`, `FEXTNVM6`, `KABGTXD` and `FFLT_DBG`. Our [rules](../../README.md#rules-for-drivers-written-with-an-ai) want the approval of a person first.
- **The permanent memory is never written,** and its checksum is not checked. The card loads the settings of its PHY from there by itself, so `GATE_PHY_CFG` is cleared. FreeBSD reads them from the flash memory and writes them one by one.
- **A software lock on the PHY that is left over is removed.** No other software uses the card.
- **The rings are not emptied before a reset.** It needs access to the PCI configuration, which a driver cell does not have. If a card of a chipset stays silent after a crash of its driver, switch the PC off and on.
- **Not used:** flow control, energy efficient Ethernet, interrupts, and the settings for delays while the PC saves power.

The cards I217, I218 and those of chipsets from generation 500 on need further steps and are not in `driver.toml`.
