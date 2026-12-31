---
title: Connect the board
description: Connect HANDPoly or Raspberry Pi Pico 2 and find its hardware ID.
sidebar:
  order: 3
---

Start with one HAND board and leave the target disconnected. If it already runs HAND firmware, skip to the [HANDPoly connectors](#identify-the-handpoly-connectors) or [Pico 2 pinout](#pico-2-pinout).

## Flash the HAND firmware

Use the UF2 for your **HAND board**. If [GitHub Releases](%REPO%/releases) has no matching prebuilt UF2, [build it from source](/docs/contributing/#firmware).

| HAND board | Firmware file |
| --- | --- |
| HANDPoly | `hand-fw-hand_rp2354b.uf2` |
| Raspberry Pi Pico 2 | `hand-fw-pico2.uf2` |

Flashing replaces the program on the board. Back up any data you need first.

1. Enter BOOTSEL mode.
   - **Pico 2** — Hold BOOTSEL while connecting the Micro USB data cable, then release the button.
   - **HANDPoly** — Connect the [PC port and power supply](#identify-the-handpoly-connectors) and follow the BOOTSEL procedure for your board revision.
2. Copy the matching `.uf2` file to the USB drive that appears. Keep the board connected while it writes the firmware.
3. Wait for the drive to disappear and the board to restart, then [check the connection](#check-the-connection).

## Identify the HANDPoly connectors

<figure class="hand-port-map">

![HANDPoly connectors. PC sits beside the three USB-A ports. The 5V IN and 5V OUT ports sit beside the barrel jack.](/images/hand-concept.webp)

</figure>

`UART VIO` marks the UART voltage jumpers. Check the labels on your board, as layouts can vary by revision.

| Label | Connection |
| --- | --- |
| `PC` | Connect a USB-C data cable to the host for board discovery. |
| `5V IN` | The board's 5 V supply input. Connect a supply rated for your board revision, then turn on the power switch. |
| `5V OUT` | Switched power for the target. It shares the `5v` rail switch. Never plug a power adapter into this output. |
| `12V IN` | DC input for the 12 V output. It cannot replace `5V IN`. |

Check [UART levels and wiring](/docs/hardware/#uart-wiring-and-logic-levels) before connecting a target. The `SWD` header in the diagram is for debugging and flashing. Once HANDPoly is connected, [check the connection](#check-the-connection).

## Pico 2 pinout

Connect Pico 2 to your computer with a Micro USB data cable. This is all you need to [check the connection](#check-the-connection).

<figure class="hand-port-map pico-2">

![Pico 2 viewed from above with Micro USB at the top right. GP4 and GP5 on the upper row carry serial data. GP16 and GP17 on the lower row debug the target. Each pair has an adjacent GND pin.](/images/pico-2.webp)

</figure>

The number after `GP` identifies the GPIO. Physical pin numbers appear in parentheses. Disconnect power and check logic levels before wiring. Power the target separately.

| Pico 2 | Target wiring |
| --- | --- |
| `GP4` (6) | Connect TX to target RX to send commands. |
| `GP5` (7) | Connect RX to target TX to read logs. |
| `GP16` (21) | Connect to SWCLK for the debug clock. |
| `GP17` (22) | Connect to SWDIO for debug data. |
| `GND` (8/23) | Connect either pin to target GND for a common ground. |

**Use GP16 and GP17 to debug the target.** The three pads marked `DEBUG` at the end of the board are for debugging Pico 2 itself. GP16 and GP17 default to SWD and can [switch to UART0](/docs/hardware/#raspberry-pi-pico-2) without interrupting the console on GP4 and GP5.

## Check the connection

```bash
hand device list
hand device status --json
```

- In `device list`, find the row with `ONLINE` set to `yes`. Copy the 16 uppercase hexadecimal digits in `HW_ID`.
- A `reachable` value of `true` in `device status` confirms that the board responded. If the board is missing or unresponsive, [check the connection](/docs/guides/troubleshooting/#board-missing).

If you only need logs, you can now [connect the console and read its output](/docs/guides/channel-multiplexing/#read-serial-logs).

## Selecting a board

`hand device status` queries all online boards by default. To query just one, replace the example ID with your hardware ID.

```bash
hand device status --device 05B8FFD649769855
```

**Both `device setup` and `plugin info` require `--device` even with one board connected.** The plugin `model` pairs configurations and cannot select a board.
