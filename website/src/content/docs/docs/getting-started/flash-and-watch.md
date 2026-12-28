---
title: Flash and watch
description: Power on the target, flash the firmware and check serial output in the terminal.
sidebar:
  order: 5
---

The HANDPoly plugin in this example defines a `power_on` function and a download target named `swd`.

If you use a Raspberry Pi Pico 2, power the target separately, skip `hand call power_on` and choose a download target that does not use HANDPoly power hooks.

```bash
# Call a Python function defined in your board's plugin script
hand call power_on

# Run a declared download target (pre_download -> programmer -> post_download)
hand download build/firmware.elf --target swd

# Read recent serial output without disturbing any open terminal
hand channel read serial:0 --tail 8k

# Or attach in raw terminal mode (Ctrl-A Ctrl-C detaches)
hand channel attach serial:0 --tail 2k --record boot.log
```

- `hand call` runs the function in the board's persistent REPL session. It interprets each positional argument as a boolean, `null`, a number or a string.
- `hand download` reserves the board for the programmer. It also reserves a channel if the download target specifies one. The target's `pre_download` and `post_download` hooks run before and after programming, respectively.
- `hand channel read` leaves the data in the buffer. Repeating the command returns the same bytes if no new data has arrived.
- `hand channel attach` connects your terminal to the channel. When a programmer takes over the channel, output pauses and the terminal stays connected. Output resumes automatically when the daemon starts capturing data again.
