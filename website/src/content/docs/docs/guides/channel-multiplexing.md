---
title: Channel multiplexing
description: Share one serial port between a live terminal, an agent and an external flasher.
sidebar:
  order: 2
---

The HAND daemon manages the serial ports. It keeps a ring buffer for each channel and continues to capture data even when no terminal is open. A terminal and an agent can read the same channel at the same time. During flashing, a programmer can take exclusive control of the channel.

## Attach a terminal

```bash
hand channel attach serial:0 --tail 1k --record run.bin
```

- `--tail` sets how many buffered bytes to replay before displaying live output. The default is `0`.
- `--record` saves incoming bytes to a file. It excludes keyboard input.
- Press `Ctrl-A Ctrl-C` to detach or `Ctrl-A Ctrl-A` to send a single `0x01` byte. Pressing `Ctrl-C` alone sends it to the channel.
- Several terminals can attach to the same channel. The daemon continues capturing data after you detach.

## Read and send while attached

```bash
hand channel read serial:0 --tail 256
hand channel send serial:0 "status" --json
```

`read` leaves the data in the buffer. If no new bytes arrive between reads, repeating the command returns the same bytes.

`send` appends the channel's configured line ending to UTF-8 text. To send raw bytes, use `--raw <HEX>`.

## Channel names

Specify a channel by its standard identifier (`serial:0` through `serial:3` or `swd:0`) or by the alias in the plugin configuration.

Set the baud rate, line ending, parity and alias in the plugin configuration, then publish it with `hand device setup`. The host has no separate command for these settings.

```bash
hand channel ls
```

`channel ls` lists bound channels in order by identifier. For each channel, it shows the alias, transport and current state (`capturing`, `offline` or `lent`).
