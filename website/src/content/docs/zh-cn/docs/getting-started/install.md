---
title: 安装 hand
description: 从源码安装 hand 命令行工具，查看内置手册。
sidebar:
  order: 2
---

在仓库根目录运行以下命令，从源码安装 `hand`。

```bash
cargo install --path host/crates/hand --locked
```

安装完成后，查看版本号和内置手册。

```bash
hand --version
hand --skill
```

`hand --skill` 将完整的智能体手册写入标准输出。该命令可离线运行，不会启动或查询守护进程，也不会访问状态目录或硬件设备。

## 守护进程

每个操作系统用户都有独立的 HAND 守护进程。首次执行需要守护进程的命令时，`hand` 会自动启动它。命令结束后，守护进程继续在后台运行。

Unix 上的状态目录为 `$HOME/.local/state/hand`，Windows 上为 `%LOCALAPPDATA%\hand`。可用以下命令查询守护进程的运行状态。

```bash
hand daemon status --json
```

`hand daemon status` 只查询状态，不会启动守护进程。如果没有收到响应，命令会返回 `running: false`，退出码为 `0`。
