---
title: Install hand
description: Install the hand CLI from a prebuilt binary or from source and check its version.
sidebar:
  order: 2
---

If you use WSL2, first [choose whether Windows or Linux will access the USB devices](/docs/guides/troubleshooting/#check-usb-access) and install `hand` on that system.

## Use a prebuilt CLI

Check [GitHub Releases](%REPO%/releases) for a `hand` binary matching your operating system and CPU architecture. If there is no release or no matching file under **Assets**, [install from source](#install-from-source).

Download the matching file and extract it if needed.

- **Windows** — Place `hand.exe` in a folder such as `%USERPROFILE%\bin` and add that folder to your user `Path` in Environment Variables.
- **Linux and macOS** — Place `hand` in `~/.local/bin` and add that directory to your `PATH` if needed. Run `chmod u+x ~/.local/bin/hand` to make it executable.

Open a new terminal and [verify the installation](#verify-the-installation).

## Install from source

Install Git and the [Rust toolchain](https://rustup.rs/). If you already have the [source](%REPO%), skip the clone step and go to the repository root.

```bash
git clone https://github.com/XiaoMi/handpoly.git
cd handpoly
```

Install the CLI from the repository root.

```bash
cargo install --path host/crates/hand --locked
```

## Verify the installation

```bash
hand --version
```

Once you see `hand` and a version number, [connect the board](/docs/getting-started/connect/). You can run `hand --skill` to read the full CLI manual offline.

## The daemon

`hand` starts its background service on demand. No separate installation is needed. If the service is unreachable, see [Daemon unresponsive](/docs/guides/troubleshooting/#daemon-unresponsive).
