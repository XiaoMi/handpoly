---
title: 端口租借
description: 了解 hand download 如何占用板卡和通道，以及烧录期间终端如何处理输入和输出。
sidebar:
  order: 4
---

`esptool`、`stm32flash`、`probe-rs` 等烧录工具需要独占串口或调试器。`hand download` 通过租借机制，让烧录器在烧录期间独占板卡。

## 一次烧录做了什么

1. 租借板卡。只有烧录目标指定了通道时，才一并租借该通道。
2. 将固件镜像路径转换为绝对路径，检查文件是否存在、是否为普通文件以及是否可读。
3. 在板卡上执行该目标的 `pre_download` 钩子。
4. 运行烧录器。
5. 仅在烧录成功且通过已配置的成功标记检查后，执行 `post_download` 钩子。
6. 无论烧录成功还是失败，都要归还已租借的资源，且只归还一次。

HAND 只执行烧录目标中配置的钩子。即使脚本中有同名函数，未配置的钩子也不会执行。

如果目标板需要串口指令才能进入引导程序，请在 **执行 `hand download` 之前** 发送。烧录器独占通道后，`hand channel send` 无法再使用该通道。

## 已打开的 attach 会看到什么

如果烧录器占用了终端正在使用的通道，`hand channel attach` 会暂停输出并保持连接。每当状态变化时，终端都会在标准错误流（`stderr`）中显示一条带时间戳的消息。

```text
2026-11-09T08:12:31Z serial:0 lent to download; waiting for the lease to end (Ctrl-A Ctrl-C detaches)
2026-11-09T08:12:47Z serial:0 lease ended; waiting for capture to resume automatically
2026-11-09T08:12:49Z serial:0 capture resumed
```

暂停期间，HAND 会丢弃键盘输入，每次暂停只在首次输入时发出警告。数据采集恢复后，终端会沿用原连接继续显示输出，不会重复回放 `--tail` 指定的数据，也不会截断 `--record` 指定的文件。

## 不占用通道的烧录

只通过 SWD 烧录时，通常无需占用 HAND 串口。如果烧录目标未指定 `channel`，HAND 仍会独占板卡以执行上下电钩子。所有 UART 继续采集数据，输出中的 `channel` 和 `port` 均为 `null`。
