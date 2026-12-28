---
title: Connect the board
description: Connect HANDPoly or Raspberry Pi Pico 2 and find its hardware ID.
sidebar:
  order: 3
---

Connect the board to the host with a USB data cable. Use the USB-C port marked **PC** on HANDPoly or the Micro USB port on Raspberry Pi Pico 2. Run these commands to find the board and check its status.

```bash
hand device list
hand device status --json
```

Start with `hand device list` to find all connected boards, including those you haven't configured yet. `hand device status` queries the daemon for the current status of each online board.

## Selecting a board

Use the `hw_id` from the device list with `--device`. This ID consists of 16 uppercase hexadecimal digits, such as `05B8FFD649769855`. You can omit `--device` if only one board is connected. The `model` field in the plugin configuration identifies the product in reports. You cannot use it to select a board.

```bash
hand device status --device 05B8FFD649769855
```

:::note
Keep exactly one board online when running channel commands (`hand channel ls|read|send|attach`) so the daemon can match each port to the correct channel.
:::
