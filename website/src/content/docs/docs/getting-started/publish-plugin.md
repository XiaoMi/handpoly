---
title: Publish your first plugin
description: Check a plugin offline, publish it and call a function to read the board identifier.
sidebar:
  order: 4
---

A plugin pairs a configuration file with a MicroPython script that runs on the HAND board. This example reads the board identifier without a target or any changes to power or pins.

## Create two files

Create a `.hand` folder inside an empty project directory. **Run the following commands from the project directory.** Stay one level above `.hand`.

```text
my-project/
└── .hand/
    ├── plugin.json
    └── actions.py
```

`model` names the product. The `script` path is relative to `plugin.json`.

```json title=".hand/plugin.json"
{
  "model": "bench-demo",
  "script": "actions.py"
}
```

The `status` function prints the board identifier.

```python title=".hand/actions.py"
import hand

def status():
    print(hand.board)
```

## Check the plugin offline

```bash
hand plugin check .hand/plugin.json
```

Check that `model` is `bench-demo` and `script.path` points to your script. This step needs no board and does not run the script.

## Publish to the board

![device setup packages the configuration and script on the board, call runs a function there, and download passes a host image to a programmer for the target.](/images/plugin-flow.svg)

`device setup` writes the plugin to the HAND board and reads it back to verify it. DUT in the diagram is the optional target for the next step. Its firmware image stays on the computer.

:::caution[Publishing replaces the current plugin]
Stop the running product first. Replace the example ID in both commands with the `HW_ID` from `hand device list`. To keep the old plugin, export it to a new directory with `hand device dump --to backup --device 05B8FFD649769855` and verify the backup before publishing.
:::

```bash
hand device setup --device 05B8FFD649769855
```

Look for `dut: bench-demo` after a successful publish. This example leaves the UART pin assignments unchanged, so you can continue without restarting.

## Verify the first call

```bash
hand call status --json
```

Look for `hand_rp2354b` (HANDPoly) or `pico2` (Pico 2) in `stdout`. This confirms your first call worked. If it failed, see [Plugin or script errors](/docs/guides/troubleshooting/#plugin-or-script-errors).

<span id="local-overrides-while-developing"></span>

Stay in the project directory to [edit and test the script](/docs/guides/board-scripts/). If you have a target, you can also [flash its firmware](/docs/getting-started/flash-and-watch/).
