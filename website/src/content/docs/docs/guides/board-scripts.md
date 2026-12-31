---
title: Write board scripts
description: Pass arguments to hand call, inspect board resources and tell which copy of your script is running.
sidebar:
  order: 3
---

Start with [your first plugin](/docs/getting-started/publish-plugin/). `hand call` runs a function in the board's MicroPython session. This example reads the debug mode, power switches and signal routes. You can leave the target unpowered.

## Pass an argument

Edit `.hand/actions.py` in your project. Keep the published `model` in `plugin.json` and replace the script with the following code.

```python title=".hand/actions.py"
import hand

def status(details=False):
    print("board", hand.board)
    print("debug", hand.debug.state())
    if details:
        for name in hand.power.names():
            print(name, hand.power.rail(name).state())
        for name in hand.mux.names():
            print(name, hand.mux(name).state())
```

```bash
hand plugin check .hand/plugin.json
hand call status
hand call status true --json
```

The first call prints the board identifier and debug mode. The second parses `true` as the Python boolean `True` and returns the details in the JSON `stdout` field.

- **HANDPoly** also lists the power switches and the current routes for `uart1`, `uart2` and `usb`. A switch state cannot tell you the actual output voltage.
- **Pico 2** prints just the board identifier and debug mode. Both `hand.power.names()` and `hand.mux.names()` return empty tuples.

See the [CLI reference](/docs/reference/cli/) for other argument types and shell quoting rules.

## Identify the running script

Check these fields in the output of `hand call status true --json`.

| Field | Meaning |
| --- | --- |
| `source` | `local` selects the current project. `board` selects the published package. |
| `injected` | `true` means this call loaded the script. `false` reuses the script in the session and still runs the function. |
| `stdout`, `truncated` | `stdout` captures `print()` output. A `truncated` value of `true` means the capture is incomplete. |

Change a `print()` line, save the file and repeat the command. In the same session, a change in script content triggers a reload. An immediate repeat normally shows `injected: false` and preserves global variables. Do not rely on globals surviving reconnection.

<details>
<summary>Compare local and published scripts (optional)</summary>

Compare two runs of `hand call status --json`. Omit `true` both times because the original published `status()` takes no arguments.

1. Run it in the project directory. Look for `local` in `source`.
2. Repeat it in a second terminal in a directory without `.hand/plugin.json`. Look for `board`.
3. Return to the first terminal to continue in your project directory.

</details>

## When to publish again

[Publish again](/docs/getting-started/publish-plugin/#publish-to-the-board) to make the new functions available on another computer or apply new channel settings. If the local file fails, check [how HAND selects a configuration](/docs/reference/plugin-manifest/#local-and-published-configurations).

The [board module manual](%REPO%/blob/main/firmware/docs/hand-module.md) lists the power and routing controls. To run a function automatically before or after programming, declare its hook in the [download target](/docs/reference/plugin-manifest/#download-targets).
