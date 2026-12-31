---
title: Flash and watch
description: Use probe-rs over SWD to flash a separately powered target and verify startup.
sidebar:
  label: Flash the target (optional)
  order: 5
---

Use the SWD debug interface to write firmware to the **target**. The target has its own supply, and the starter plugin defines only `status`. Skip `hand call power_on` from the homepage example. To see output without flashing, [read serial logs](/docs/guides/channel-multiplexing/#read-serial-logs).

## Prepare the target and image

1. Get the firmware file (ELF) built for your chip. [Install probe-rs](https://probe.rs/docs/getting-started/installation/) and run `probe-rs --version` to verify the installation.
2. **Disconnect power.** Check [pin assignments and logic levels](/docs/hardware/) before wiring SWCLK, SWDIO and GND. Use J19 on HANDPoly or GPIO16 (SWCLK) and GPIO17 (SWDIO) on [Pico 2](/docs/getting-started/connect/#pico-2-pinout). The debug pins must be in `swd` mode.
3. For startup logs, also connect the target's serial console (UART) to `serial:0`. Join the grounds, leave HANDPoly power outputs disconnected and check the wiring before applying power.

## Add the SWD download target

Work in the project directory for [your first plugin](/docs/getting-started/publish-plugin/).

1. Keep `actions.py` and replace `.hand/plugin.json` with the [SWD configuration example](/docs/reference/plugin-manifest/#swd-configuration-example).
2. Run `probe-rs chip list` and replace the value after `--chip` with your chip name. If using the console, match `baud_rate` to its baud rate.
3. Check the configuration. This step does not start the programmer or inspect the image.

```bash
hand plugin check .hand/plugin.json
```

If `model` matches the published plugin, the new `swd` target works from this directory. [Publish again](/docs/getting-started/publish-plugin/#publish-to-the-board) to apply changes to channel aliases or baud rates.

:::caution[Flashing overwrites target flash memory]
Connect only the intended board and probe. Verify the chip, supply and image. Replace the example path with the actual ELF file path.
:::

```bash
hand download build/firmware.elf --target swd
```

## Verify startup

If [programming failed](/docs/guides/troubleshooting/#programming-failed), check the error first. After success, reset or power cycle the target as needed.

- With a console, [read the logs](/docs/guides/channel-multiplexing/#read-serial-logs). Look for the new version or a distinct startup message to rule out old buffered data.
- Without a console, check for a change you expect from the new firmware, such as a new LED blink pattern.
