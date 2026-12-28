---
title: Product plugin document
description: Configure channels, the MicroPython script and download targets in .hand/plugin.json.
sidebar:
  order: 3
---

Use `.hand/plugin.json` to specify the MicroPython script that runs on the board, set channel aliases and baud rates, and define download targets.

```json
{
  "version": "1.0",
  "model": "smart-lock",
  "script": "actions.py",
  "channels": [
    { "channel": "serial:0", "alias": "log", "baud_rate": 921600 }
  ],
  "download": {
    "targets": [
      {
        "name": "swd",
        "command": ["probe-rs", "download", "--chip", "STM32F401RETx", "{image}"],
        "image": "build/app.elf",
        "pre_download": "power_on",
        "post_download": "power_cycle"
      }
    ]
  }
}
```

## Validate, publish, export

| Command | What it does |
| --- | --- |
| `hand plugin check .hand/plugin.json` | Checks the configuration offline without a board or daemon. Writes no files. |
| `hand device setup --device <HW_ID>` | Builds the package, writes it to `/product/plugin.pkg` on the board, then reads it back and compares the bytes. |
| `hand device dump --to <DIR>` | Exports the configuration to `<DIR>/plugin.json` and the script to its own file, preserving the original bytes of both. |
| `hand plugin info --device <HW_ID>` | Shows the layout of the package on the selected board without running the script. |

## Which document applies

- By default, `hand call` and `hand download` use the package published on the board (`source: board`).
- If the current working directory contains `.hand/plugin.json` and its `model` matches the published package, both commands use the local configuration (`source: local`).
- If the local configuration is invalid or the models differ, the command fails without falling back to the published package.
- Channel commands always use the package published on the board.

See [openspec/specs/product-plugin/spec.md](%REPO%/blob/main/openspec/specs/product-plugin/spec.md) for the full plugin specification.
