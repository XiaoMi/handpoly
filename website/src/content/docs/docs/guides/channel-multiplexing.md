---
title: Read and share a serial port
description: Read serial logs, keep a terminal attached and use a second terminal to read or send data.
sidebar:
  order: 2
---

## Read serial logs

If the serial console (UART) is wired, list the channels. You can read logs without flashing the target.

For initial wiring, disconnect power and check the [HANDPoly](/docs/hardware/#uart-wiring-and-logic-levels) or [Pico 2](/docs/hardware/#raspberry-pi-pico-2) pinout and logic levels. Connect target TX to board RX and join the grounds. To send commands, also connect board TX to target RX. Verify the wiring before powering up.

```bash
hand channel ls
```

Replace `serial:0` with the wired port from `CHANNEL`. Without a published plugin, built-in UARTs default to 115200 baud, 8 data bits, no parity and 1 stop bit. If your target differs, [adjust the settings](#channel-names) first.

```bash
hand channel read serial:0 --tail 8k
```

This reads up to 8 KiB of recent data without clearing the buffer. If no new logs appear, [check the channel state](#reading-channel-status).

## Attach a terminal

Run this in the first terminal for live output. Press `Ctrl-A` then `Ctrl-C` to detach. Pressing `Ctrl-C` alone sends it to the target.

```bash
hand channel attach serial:0 --tail 1k
```

`--tail 1k` replays the last 1 KiB before showing live bytes. Omit it for live data only. Several terminals can attach at once. Capture continues after you detach. Press `Ctrl-A` twice to send a single `0x01` byte.

## Read and send while attached

Keep the first terminal attached. In a **second terminal**, read the last 256 bytes. An agent can do the same without interrupting either terminal.

```bash
hand channel read serial:0 --tail 256
```

Only send this example if your target accepts a `status` command. `send` sends text to the target. `hand call status` runs a Python function on the HAND board.

```bash
hand channel send serial:0 "status" --json
```

`send` appends the configured line ending to UTF-8 text. Use `--raw <HEX>` for raw bytes.

## Record logs

**`--record` clears an existing file.** Choose a new filename before adding `--record run.bin` to the attach command. This records replayed and incoming bytes, excluding keyboard input. The buffer is bounded, so earlier bytes may be missing.

## Channel names

Use a channel name such as `serial:0` or a published alias. To change the baud rate, parity, line ending or alias, edit the [plugin configuration](/docs/reference/plugin-manifest/#common-fields) and [publish it](/docs/getting-started/publish-plugin/#publish-to-the-board).

## Reading channel status

`hand channel ls` lists bound channels in order by identifier. `PORT` maps a channel to the OS name, such as `COM5` or `/dev/ttyUSB0`. A dash (`null` in JSON) means the channel has no dedicated OS port. Check `STATE` for availability.

| State | What the daemon is doing |
| --- | --- |
| `capturing` | Collecting bytes in a bounded buffer. The target may still be silent. |
| `offline` | Unable to collect new bytes. You can still read retained data. |
| `lent` | [Lending the port](/docs/guides/port-leasing/) exclusively to a programmer. An existing terminal waits for capture to resume. |

Use `hand channel attach` to interact with a managed port. Opening it directly in another terminal program can interfere with capture. See [Troubleshooting](/docs/guides/troubleshooting/#no-new-serial-logs) for checks by state.
