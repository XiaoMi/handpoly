---
title: HANDPoly Documentation
description: Install hand, connect a board and publish a plugin so a coding agent or CI job can control your hardware.
---

**HANDPoly** (Hardware Automation aNd Debugger) is abbreviated as **HAND** in the documentation and codebase. The CLI command is `hand`.

The HAND daemon runs on your computer and communicates with a HANDPoly board or Raspberry Pi Pico 2. Both boards can read serial logs and use the SWD interface to debug or flash a target. The HANDPoly board can also switch target power on and off and route USB and UART signals.

## Start here

| If you want to… | Go to |
| --- | --- |
| Install `hand` and connect a board | [Getting started](/docs/getting-started/) |
| Check connectors, logic levels and wiring | [Hardware](/docs/hardware/) |
| Read logs or share a console across terminals | [Read and share a serial port](/docs/guides/channel-multiplexing/#read-serial-logs) |
| Run a MicroPython function on the board | [Write board scripts](/docs/guides/board-scripts/) |
| Install firmware on the target | [Flash and watch](/docs/getting-started/flash-and-watch/) |
| Look up commands, flags and output formats | [CLI reference](/docs/reference/cli/) |
| Diagnose a missing board or a failed download | [Troubleshooting](/docs/guides/troubleshooting/) |
| Build and verify the project | [Contributing](/docs/contributing/) |

## How HAND is put together

- **The board** runs MicroPython, drives GPIOs and responds to commands over the control link.
- **The daemon** manages the serial ports and the control link. It stores recent data from each channel in a separate ring buffer.
- **`hand`** is the command-line client. It sends requests to the daemon, prints the result and exits.

Run `hand --skill` to print the complete CLI manual offline. You can read it without starting the daemon or connecting a board.
