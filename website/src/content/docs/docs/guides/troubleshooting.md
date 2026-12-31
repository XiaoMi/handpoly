---
title: Troubleshooting
description: Diagnose missing boards, silent serial ports, invalid plugins and failed downloads.
sidebar:
  order: 5
---

Start with the operation that failed. An [offline plugin check](#plugin-or-script-errors) needs no board. For JSON errors, read `kind`, `message` and the optional `hint`.

## Board missing

```bash
hand device list
hand device status --json
```

- **Empty device list.** Check the [HAND firmware](/docs/getting-started/connect/#flash-the-hand-firmware) for your board and use a USB data cable. On HANDPoly, use the `PC` port. Check the [connectors](/docs/getting-started/connect/) and [USB permissions](#check-usb-access).
- **`reachable` is `false`.** Read the board's `error` field and check the control port and device permissions.
- **`channel-not-found`.** Check `HW_ID` with `hand device list` and the channel name with `hand channel ls`.
- **`channel-attribution-ambiguous`.** Try one board first. If several ports still match the same channel, `--device` cannot resolve the ambiguity. Check USB enumeration and interface settings.

## No new serial logs

Check `STATE` in `hand channel ls`.

| State | Next check |
| --- | --- |
| `capturing` | Check that the target emits logs. Verify common ground, TX/RX direction, [logic level](/docs/hardware/#uart-wiring-and-logic-levels) and baud rate. The target may use separate programming and console ports. |
| `offline` | For `channel-offline`, close other programs holding the port and check the cable and permissions. `read` can still return old bytes. |
| `lent` | For `channel-lent`, wait for the programmer to [return the port](/docs/guides/port-leasing/). Existing attachments resume automatically. |

If a change to serial settings has no effect, check the [published configuration and restart conditions](/docs/reference/plugin-manifest/#local-and-published-configurations).

## Plugin or script errors

Check the local files offline from the project directory.

```bash
hand plugin check .hand/plugin.json
```

If the check passes but the call fails, connect the board and inspect the published package. Replace the example ID with your `HW_ID`.

```bash
hand plugin info --device 05B8FFD649769855
```

- **`config-invalid`.** Check the file path in the error, the `model` and the function name. [Publish the plugin](/docs/getting-started/publish-plugin/#publish-to-the-board) before the first call. If the error includes a Python traceback, start with the script line it identifies.
- **`channel-client-too-slow` from `hand call`.** Script delivery and the function call share a five-second budget. Look for blocking waits or endless loops in both top-level code and the function.
- **`device-provision-failed` from `device setup`.** Check the connection and the package write or read-back error.

## Programming failed

If `download` returns `device-provision-failed`, inspect the programmer's exit status and the end of its output. If the target declares `success`, a missing success marker fails the run even at exit code `0`. A failed programmer skips `post_download`. Check power and boot mode before retrying.

If the programmer never started, check the image path, the executable and `--target`. When using the board's package, pass the host image path on the command line.

## Daemon unresponsive

Run `hand daemon status --json`. This command only checks status. When the daemon has yet to start, `running: false` and exit code `0` are normal. Run `hand device list` to start it on demand.

Each OS user has a separate daemon that keeps running after the command exits. The state directory is `$HOME/.local/state/hand` on Unix and `%LOCALAPPDATA%\hand` on Windows.

To restart after an upgrade, end other sessions and external programming jobs first. Run `hand daemon stop` followed by `hand device list`. Stopping the daemon leaves external programmers running.

## Check USB access

Check devices on the system running `hand`. The board's control port, serial bridge and SWD probe may require different permissions.

<details>
<summary>Linux</summary>

Compare `lsusb` and `ls -l /dev/ttyACM* /dev/ttyUSB*` before and after connecting the board. For `Permission denied`, use `id -nG` to check membership in the group that owns the port (often `dialout`). Ask an administrator for access to the relevant devices and log in again. If only SWD fails with a permission error, install the programmer's udev rules for the probe. Avoid granting everyone access to every serial port.

</details>

<details>
<summary>Windows</summary>

In Device Manager, check which USB devices and COM ports appear when you connect the board. Check the driver for any device with a warning icon.

</details>

<details>
<summary>macOS</summary>

Look under System Information → USB and compare `ls /dev/cu.*` before and after connection. Allow the accessory to connect if macOS prompts you.

</details>

<details>
<summary>WSL2</summary>

To keep USB devices on Windows, install `hand` there and run `hand.exe device list` from WSL2. Continue with `hand.exe` and use paths accessible to Windows.

To use the Linux build instead, follow [Microsoft's USB guide](https://learn.microsoft.com/en-us/windows/wsl/connect-usb) to install usbipd-win. Keep WSL2 running and run `usbipd list` in PowerShell. Identify each USB device you need on the board and replace `<BUSID>` with its bus ID.

```powershell
usbipd bind --busid <BUSID>
usbipd attach --wsl --busid <BUSID>
```

Run `bind` once as administrator to share a device. Run `attach` in regular PowerShell and repeat after reconnecting. Check `lsusb` in WSL2 and follow the Linux permissions steps above. Windows cannot use a device while it is attached to WSL2.

</details>
