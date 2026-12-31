---
title: Product plugin document
description: Configure channels, the MicroPython script and download targets in .hand/plugin.json.
sidebar:
  order: 3
---

## SWD configuration example

This configuration extends [your first plugin](/docs/getting-started/publish-plugin/) with a console alias and one SWD download target. Keep the same `actions.py`.

```json title=".hand/plugin.json"
{
  "model": "bench-demo",
  "script": "actions.py",
  "channels": [
    { "channel": "serial:0", "alias": "log", "baud_rate": 115200 }
  ],
  "download": {
    "targets": [
      {
        "name": "swd",
        "command": ["probe-rs", "download", "--chip", "STM32F401RETx", "{image}"]
      }
    ]
  }
}
```

## Common fields

| Field | Purpose |
| --- | --- |
| `model` | Required, nonempty and free of whitespace. Pairs the project with a published plugin. Use `HW_ID` from the device list to select a physical board. |
| `script` | Required path to one UTF-8 script, relative to `plugin.json`. Keep it independent of other Python files in its directory. |
| `channels` | Optional. Configure each channel once. Each `alias` must be unique. Match `baud_rate` to the target and set `line_ending` for text sends. |
| `download.targets` | Declare one or more uniquely named targets for flashing. With several targets, select one with `--target`. |

## Download targets

- `command` is an argument array. The first entry names the host programmer. `{image}` expands to the absolute image path. Later arguments can use `{tool_dir}` for the programmer's directory.
- `image` sets an optional default path relative to `plugin.json`. An image passed on the command line takes priority. When using the board's package, always pass the image explicitly.
- `channel` names the serial channel to lease. A UART programmer can use `{port}` and `{baud_rate}` for the OS port and baud rate. The SWD example omits `channel`, so neither placeholder is available. Serial capture continues [during the lease](/docs/guides/port-leasing/#downloads-without-a-channel).
- `pre_download` and `post_download` name [board functions](/docs/guides/board-scripts/) to run before programming and after success. For optional success markers, see `success` in the [CLI reference](/docs/reference/cli/).

## Validate, publish, export

| Command | What it does |
| --- | --- |
| `hand plugin check .hand/plugin.json` | Checks the configuration offline without a board or daemon. Writes no files. |
| `hand device setup --device <HW_ID>` | Builds the package, writes it to `/product/plugin.pkg` on the board, then reads it back and compares the bytes. |
| `hand device dump --to <DIR>` | Exports the configuration to `<DIR>/plugin.json` and the script to its own file, preserving the original bytes of both. |
| `hand plugin info --device <HW_ID>` | Shows the layout of the package on the selected board without running the script. |

<span id="which-document-applies"></span>

## Local and published configurations

- By default, `hand call` and `hand download` use the package published on the board (`source: board`).
- If the current working directory contains `.hand/plugin.json` and its `model` matches the published package, both commands use the local configuration (`source: local`).
- If the local configuration is invalid or the models differ, the command fails without falling back to the published package.
- `hand channel` uses published channel settings or built-in defaults where settings are absent. [Publish again](/docs/getting-started/publish-plugin/#publish-to-the-board) to apply local edits to serial settings.

If you add or change a UART on the board's pins using a `carriers` entry with `device` set to `board`, restart the board after publishing. Changing only a baud rate or alias needs no restart.

See [openspec/specs/product-plugin/spec.md](%REPO%/blob/main/openspec/specs/product-plugin/spec.md) for the full plugin specification.
