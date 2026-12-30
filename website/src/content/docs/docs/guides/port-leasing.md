---
title: Port leasing
description: How hand download reserves a board and what happens to an open terminal during flashing.
sidebar:
  order: 4
---

Programmers such as `esptool`, `stm32flash` and `probe-rs` need exclusive access to a serial port or debug probe. `hand download` reserves the board for the duration of the operation. This temporary reservation is called a lease.

## What a download does

1. Acquire a lease on the board. Include a channel only if the download target specifies one.
2. Resolve the firmware image path to an absolute path and check that it points to an existing, readable regular file.
3. Run the target's `pre_download` hook on the board.
4. Run the programmer.
5. Run the target's `post_download` hook only if programming succeeded, including any configured success checks.
6. Release the lease exactly once, whether the download succeeds or fails.

HAND runs a hook only if the download target specifies it, even when the script defines a function with the expected name.

If the target requires a serial command to enter its bootloader, send it **before** starting `hand download`. Once the programmer holds the channel, `hand channel send` cannot use it.

## What an open attachment sees

If the programmer takes over a channel that your terminal is using, `hand channel attach` pauses output and keeps the connection open. It writes a timestamped message to `stderr` at each stage.

```text
2026-11-09T08:12:31Z serial:0 lent to download; waiting for the lease to end (Ctrl-A Ctrl-C detaches)
2026-11-09T08:12:47Z serial:0 lease ended; waiting for capture to resume automatically
2026-11-09T08:12:49Z serial:0 capture resumed
```

HAND discards anything you type during a pause and warns you once per pause. When capture resumes, output continues on the same connection. The terminal does not replay the `--tail` data again or truncate the `--record` file.

## Downloads without a channel

An SWD-only programmer typically needs no HAND serial port. If the target omits `channel`, HAND keeps the board lease so it can run power hooks exclusively. All UARTs continue capturing data, and the report shows `null` for both `channel` and `port`.
