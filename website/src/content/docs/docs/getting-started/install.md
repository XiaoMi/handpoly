---
title: Install hand
description: Install the hand CLI from source and view the built-in manual.
sidebar:
  order: 2
---

Run the following command from the repository root to install `hand`.

```bash
cargo install --path host/crates/hand --locked
```

Check the installed version and display the built-in manual.

```bash
hand --version
hand --skill
```

`hand --skill` prints the complete agent manual to standard output. It runs offline without starting or contacting the daemon, accessing the state directory or communicating with hardware.

## The daemon

Each OS user has a separate HAND daemon. The `hand` client starts it the first time a command needs it. The daemon keeps running after the command exits. It stores its state in `$HOME/.local/state/hand` on Unix and `%LOCALAPPDATA%\hand` on Windows.

```bash
hand daemon status --json
```

`hand daemon status` checks the daemon without starting it. If the daemon does not respond, the command reports `running: false` and exits with code `0`.
