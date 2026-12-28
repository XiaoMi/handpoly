---
title: 串口通道复用
description: 让实时终端、智能体与外部烧录器共用一个串口。
sidebar:
  order: 2
---

HAND 守护进程统一管理串口，将每个通道收到的数据保存在独立的环形缓冲区中。即使没有打开终端，守护进程也会持续采集数据。终端和智能体可以同时读取同一通道，烧录器则可以在烧录期间独占该通道。

## 挂载终端

```bash
hand channel attach serial:0 --tail 1k --record run.bin
```

- `--tail` 设置回放的字节数，默认为 `0`。终端先回放最近收到的数据，再显示实时输出。
- `--record` 只将收到的字节写入文件，不记录键盘输入。
- 按 `Ctrl-A Ctrl-C` 断开终端连接，按 `Ctrl-A Ctrl-A` 发送一个 `0x01` 字节。单独按 `Ctrl-C` 时，终端会将它作为普通数据发送到通道。
- 多个终端可以同时连接同一个通道。断开终端连接后，守护进程仍会继续采集数据。

## 挂载期间读取与发送

```bash
hand channel read serial:0 --tail 256
hand channel send serial:0 "status" --json
```

`read` 不会清除缓冲区中的数据。如果两次读取之间没有新数据到达，同一条命令会返回相同的内容。

`send` 发送 UTF-8 文本时，会在末尾追加通道配置的行结束符。要发送原始字节，请使用 `--raw <HEX>`。

## 通道命名

可以用标准通道标识（`serial:0` 至 `serial:3`、`swd:0`）或插件配置中的别名指定通道。

要更改波特率、行结束符、校验位或别名，请修改插件配置文件，再运行 `hand device setup` 发布。宿主机没有单独设置这些参数的命令。

```bash
hand channel ls
```

`channel ls` 按通道标识排序，列出已绑定通道的别名、传输类型和当前状态（`capturing`、`offline` 或 `lent`）。
