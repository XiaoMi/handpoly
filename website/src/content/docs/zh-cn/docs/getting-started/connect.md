---
title: 连接板卡
description: 连接 HANDPoly 或 Raspberry Pi Pico 2，查看板卡的硬件 ID。
sidebar:
  order: 3
---

用 USB 数据线将板卡接到宿主机。HANDPoly 使用标有 **PC** 的 USB-C 接口，Raspberry Pi Pico 2 使用 Micro USB 接口。运行以下命令查看设备列表和板卡状态。

```bash
hand device list
hand device status --json
```

首次连接时，运行 `hand device list` 查看所有已连接的板卡，包括尚未配置的板卡。`hand device status` 通过守护进程查询每块在线板卡的当前状态。

## 选择板卡

用 `--device` 指定设备列表中的 `hw_id`。硬件 ID 由 16 位大写十六进制字符组成，例如 `05B8FFD649769855`。只连接了一块板卡时，可以省略 `--device`。插件配置中的 `model` 仅用于在设备信息中显示产品型号，不能用来选择板卡。

```bash
hand device status --device 05B8FFD649769855
```

:::note
运行通道命令（`hand channel ls|read|send|attach`）时，只能有一块板卡在线，这样守护进程才能确定每个端口对应的通道。
:::
