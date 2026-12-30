---
title: Connect the board
description: Connect HANDPoly or Raspberry Pi Pico 2 and find its hardware ID.
sidebar:
  order: 3
---

Start with one HAND board and leave the target disconnected. For Raspberry Pi Pico 2, connect a Micro USB data cable to the computer and skip to [Check the connection](#check-the-connection).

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

Check [UART levels and wiring](/docs/hardware/#uart-wiring-and-logic-levels) before connecting a target. The `SWD` header in the diagram is for debugging and flashing.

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
