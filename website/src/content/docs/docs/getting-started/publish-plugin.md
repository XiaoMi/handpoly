---
title: Publish your product plugin
description: Check your plugin configuration offline and publish the package to the board’s flash memory.
sidebar:
  order: 4
---

The plugin configuration file, `.hand/plugin.json`, specifies the MicroPython script to run on the board, the alias and baud rate for each channel, and the download targets. Check the configuration before publishing.

```bash
hand plugin check .hand/plugin.json
```

`plugin check` runs offline without a board or daemon and writes no files.

Before replacing a package, stop the running product. Use your board's hardware ID in the following command.

```bash
hand device setup --device 05B8FFD649769855
```

`device setup` validates the hardware ID, the configuration and the resulting package. It writes the package to `/product/plugin.pkg` on the selected board, then reads it back and compares it byte for byte with the original.

The board stores its configuration in the package. The host saves no local binding file. If you connect the board to another computer or CI runner, the channel aliases, baud rates and control functions are still available.

## Local overrides while developing

You can test changes with `hand call` and `hand download` without running `device setup` again. Both commands use `.hand/plugin.json` in the current working directory if its `model` matches the published package (`source: local`). If the local file is invalid or the models differ, the command fails without falling back to the board's package.
