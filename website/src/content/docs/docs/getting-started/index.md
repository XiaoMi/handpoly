---
title: Getting started
description: Install hand, connect a board and read its identifier with your first plugin.
sidebar:
  label: What you need
  order: 1
---

Your computer runs `hand`. The **HAND board** controls and debugs a separate board called the **target**. You only need the computer and the HAND board for the first three steps.

## Prerequisites

- A computer running Linux, Windows 10 1809 or later, or macOS, with Git and [Rust](https://rustup.rs/) installed.
- A HANDPoly board or Raspberry Pi Pico 2 running [HAND firmware](/docs/contributing/#firmware) and a matching USB data cable.

## The four steps

1. [Install hand](/docs/getting-started/install/) and check its version.
2. [Connect the board](/docs/getting-started/connect/) and copy its hardware ID.
3. [Publish your first plugin](/docs/getting-started/publish-plugin/) and call `status` to read the board identifier. **This completes the basic setup.**
4. **Optional.** Once you have a target and its firmware, [flash it and verify startup](/docs/getting-started/flash-and-watch/).

Only need [serial logs](/docs/guides/channel-multiplexing/#read-serial-logs)? After step 2 you can wire the console and read its output.
