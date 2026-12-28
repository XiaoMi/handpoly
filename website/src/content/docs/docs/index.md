---
title: HANDPoly Documentation
description: Install hand, connect a board and publish a plugin so a coding agent or CI job can control your hardware.
---

**HANDPoly** (Hardware Automation aNd Debugger) is abbreviated as **HAND** in the documentation and codebase. The CLI command is `hand`.

The HAND daemon runs on your computer and communicates with a HANDPoly board or Raspberry Pi Pico 2. Both boards support serial logging and SWD debugging. The HANDPoly board can also switch target power on and off and route USB and UART signals.

## Start here

| If you want to… | Go to |
| --- | --- |
| Install `hand` and connect a board | [Getting started](/docs/getting-started/) |
| Share a serial port between a terminal and an agent | [Channel multiplexing](/docs/guides/channel-multiplexing/) |
| Flash a target without closing your terminal | [Port leasing](/docs/guides/port-leasing/) |
| Look up commands, flags and output formats | [CLI reference](/docs/reference/cli/) |
| Wire a target to the board | [Hardware](/docs/hardware/) |
| Build and verify the project | [Contributing](/docs/contributing/) |

## How HAND is put together

- **The board** runs MicroPython, drives GPIOs and responds to commands over the control link.
- **The daemon** manages the serial ports and the control link. It stores recent data from each channel in a separate ring buffer.
- **`hand`** is the command-line client. It sends requests to the daemon, prints the result and exits.

Run `hand --skill` to print the complete CLI manual offline. You can read it without starting the daemon or connecting a board.
