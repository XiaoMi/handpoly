---
title: Getting started
description: Install hand, connect a board, publish a plugin and flash your target.
sidebar:
  label: Overview
  order: 1
---

## Prerequisites

- A board running [HAND firmware](/docs/contributing/#firmware) and a USB data cable. Use USB-C for HANDPoly or Micro USB for [Raspberry Pi Pico 2](/docs/hardware/#raspberry-pi-pico-2).
- A host running Linux, Windows 10 1809 or later, or macOS.
- The Rust toolchain to build and install `hand` from source.

## The four steps

1. [Install `hand` from source](/docs/getting-started/install/) and view the built-in manual.
2. [Connect the board](/docs/getting-started/connect/) and find its hardware ID.
3. [Publish your product plugin](/docs/getting-started/publish-plugin/) to the board's flash.
4. [Flash the target and watch the console](/docs/getting-started/flash-and-watch/). The example uses HANDPoly to power the target.

The daemon starts on demand. You don't need to install a separate service.
