---
title: Hardware
description: Compare HANDPoly and Raspberry Pi Pico 2 for serial communication, debugging and target power control.
sidebar:
  label: Overview
  order: 1
---

## HANDPoly

:::note[Open hardware coming soon]
The official HANDPoly hardware board will be open-sourced soon. Follow the [HAND repository](%REPO%) for the release announcement and hardware design files.
:::

Connect HANDPoly (`hand_rp2354b`) to the host over USB-C. Its USB 2.0 High-Speed hub (`CUB2041`) carries the control link, the USB flashing path, four UARTs and the SWD debug probe.

### UART wiring and logic levels

**Disconnect power before moving jumpers.** Check the logic level of the target's UART pins. Each HANDPoly UART can independently use 1.8 V, 3.3 V or 5 V. A target's supply voltage can differ from its UART logic level.

![Example with 3.3 V logic on both sides. Connect HANDPoly TX to target RX, RX to TX and GND to GND.](/images/uart-wiring.svg)

1. Find the jumper group for your UART and match the target's logic level. The example uses 3.3 V. Follow the markings on your board for the actual jumper position. Software cannot read or change this setting.
2. Check signal direction. Connect each transmitter to the opposite receiver and join the grounds. Some revisions label the header from the target's perspective. Verify the pinout for your revision first.
3. Confirm the power source before switching on. Leave the HANDPoly power outputs disconnected if the target has its own supply. Find the channel in the table below, then [read serial logs](/docs/guides/channel-multiplexing/#read-serial-logs).

| Board channel | Signal path |
| --- | --- |
| `serial:0` | UART0 via `hand.mux("uart1")` for the MCU1 / MCU2 pair. |
| `serial:1` | UART1 via `hand.mux("uart2")` for the MCU3 / MCU4 pair. |
| `serial:2`, `serial:3` | UART2 and UART3 connect directly, bypassing both muxes. |

The first two channels connect to the computer in `host` mode. If the console stays silent after programming, check whether the target uses a separate log port.

### Board resources

| Subsystem | On the board | Control |
| --- | --- | --- |
| **Switched outputs (7)** | `1.8V` (1.2 A), `3.3V` (1.2 A), `5V` + controlled Type-C out (≤ 2 A), `12V` (~0.5 A), `DC1`–`DC3` pass-throughs (≤ 12 V); polyfuse + TVS per output | Boot default **OFF**; `hand.power.rail("<name>").on()` / `.off()`, `hand.power.all_off()` |
| **UART channels (5)** | `serial:0`–`serial:3` via CH344Q (1.8 V / 3.3 V / 5 V by jumper) + `swd:0` on J19 | Baud/framing in `plugin.json`; `hand.mux("uart1")` (`serial:0`) & `hand.mux("uart2")` (`serial:1`) switch `host` / `external` |
| **DUT USB 2.0** | 1× USB-A High-Speed straight-through path via 2:1 mux | Boot default `host`; `hand.mux("usb").select("host" \| "external")` |
| **SWD & `swd:0`** | On-board CMSIS-DAP probe (`SWCLK`, `SWDIO`, `SWO`, `nRESET` on J19) | Boot default `swd`; `hand.debug.select("swd" \| "uart")` switches `SWCLK`/`SWDIO` |
| **Exported IO (24 pads)** | 12× 3.3 V (`GPIO28–39`), 4× fixed 1.8 V (`GPIO12–15`), 8× ADC-capable dual-use (`GPIO40–47`) | `machine.Pin` in plugin scripts (`GPIO 12–15`, `20–47`) |

### Boot state

When the HANDPoly board powers up, all power switches are off and the USB and UART muxes connect to the host. These defaults apply regardless of firmware state. You can hot-plug the target.

## Raspberry Pi Pico 2

With the `pico2` firmware, the RP2350A provides three channels over Micro USB. Pico 2 has no switched power outputs or USB/UART muxes. Power the target separately. See the [Pico 2 pinout and physical pin numbers](/docs/getting-started/connect/#pico-2-pinout) for wiring.

| Channel | Function and pins |
| --- | --- |
| `repl:0` | The MicroPython REPL uses stream 0 on the control link. |
| `serial:0` | The UART1 bridge uses GPIO4 (TX) and GPIO5 (RX). |
| `swd:0` | In `uart` mode, UART0 uses GPIO16 (TX) and GPIO17 (RX). In `swd` mode, these pins become SWCLK and SWDIO respectively. |

You can keep [reading serial logs](/docs/guides/channel-multiplexing/#read-serial-logs) on `serial:0` while switching debug modes.

## Full specification

See [doc/hardware.md](%REPO%/blob/main/doc/hardware.md) for pin assignments and channel mappings, and [firmware/docs/hand-module.md](%REPO%/blob/main/firmware/docs/hand-module.md) for the `hand` MicroPython API.
