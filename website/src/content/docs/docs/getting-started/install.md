---
title: Install hand
description: Get the source from GitHub, install the hand CLI and check its version.
sidebar:
  order: 2
---

Install Git and the [Rust toolchain](https://rustup.rs/). If you use WSL2, first [choose whether Windows or Linux will access the USB devices](/docs/guides/troubleshooting/#check-usb-access) and install `hand` on that system.

Get the [HANDPoly source](%REPO%). Skip these two lines if you already have a checkout.

```bash
git clone https://github.com/XiaoMi/handpoly.git
cd handpoly
```

From the repository root, install the CLI and check the version.

```bash
cargo install --path host/crates/hand --locked
hand --version
```

Once you see `hand` and a version number, [connect the board](/docs/getting-started/connect/). You can run `hand --skill` to read the full CLI manual offline.

## The daemon

`hand` starts its background service on demand. No separate installation is needed. If the service is unreachable, see [Daemon unresponsive](/docs/guides/troubleshooting/#daemon-unresponsive).
