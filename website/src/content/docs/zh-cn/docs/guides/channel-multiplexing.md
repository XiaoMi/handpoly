---
title: 查看与共用串口
description: 查看串口日志，在一个终端保持连接时从另一个终端读取和发送数据。
sidebar:
  order: 2
---

## 查看串口日志

已接好日志串口（UART）时，直接列出通道即可，无需烧录目标板。

首次接线请先断电，核对 [HANDPoly](/zh-cn/docs/hardware/#uart-接线与电平) 或 [Pico 2](/zh-cn/docs/hardware/#raspberry-pi-pico-2) 的引脚和电平。将目标板的 TX 接到板卡的 RX，两端 GND 相连。如需发送命令，再将板卡的 TX 接到目标板的 RX。确认后上电。

```bash
hand channel ls
```

在 `CHANNEL` 列找到接线对应的通道，替换示例中的 `serial:0`。未发布插件时，自带串口默认使用 115200 波特、8 个数据位、无校验、1 个停止位。若与目标板不一致，先[调整串口参数](#通道命名)。

```bash
hand channel read serial:0 --tail 8k
```

这条命令读取最近的最多 8 KiB 数据，不清空缓存。若没有新日志，先[检查通道状态](#如何判断通道状态)。

## 挂载终端

在第一个终端运行以下命令，持续查看输出。按 `Ctrl-A` 再按 `Ctrl-C` 退出。单独按 `Ctrl-C` 会把它发送给目标板。

```bash
hand channel attach serial:0 --tail 1k
```

`--tail 1k` 先回放最近的 1 KiB，再显示新数据。省略该选项时只显示新数据。多个终端可以同时挂载，断开后守护进程仍会采集。连按两次 `Ctrl-A` 可发送一个 `0x01` 字节。

## 挂载期间读取与发送

保持第一个终端连接，在**第二个终端**查看最近的 256 字节。智能体也可以这样读取，互不影响。

```bash
hand channel read serial:0 --tail 256
```

仅当目标板支持文本命令 `status` 时，才发送下面的示例。`send` 把文本发给目标板，`hand call status` 则在 HAND 板卡上运行 Python 函数。

```bash
hand channel send serial:0 "status" --json
```

`send` 在 UTF-8 文本末尾追加配置的行结束符。发送原始字节时用 `--raw <HEX>`。

## 保存日志

**`--record` 会清空同名文件。** 请使用新文件名，例如在挂载命令后加 `--record run.bin`。文件只记录回放和新收到的字节，可能缺少早期数据，也不含键盘输入。

## 通道命名

可使用板卡提供的标识（如 `serial:0`）或已发布的别名。要改波特率、校验位、行结束符或别名，请编辑[插件配置](/zh-cn/docs/reference/plugin-manifest/#常用字段)，再[发布到板卡](/zh-cn/docs/getting-started/publish-plugin/#发布到板卡)。

## 如何判断通道状态

`hand channel ls` 的 `PORT` 列显示系统端口，如 `COM5` 或 `/dev/ttyUSB0`。`-`（JSON 中为 `null`）表示没有独立端口。可用性看 `STATE` 列。

| 状态 | 守护进程正在做什么 |
| --- | --- |
| `capturing` | 正在采集数据，缓冲区容量有限。即使目标板暂时没有输出，仍可能显示此状态。 |
| `offline` | 暂时无法接收新数据，仍可读取缓冲区中保留的内容。 |
| `lent` | 已将端口[借给烧录器](/zh-cn/docs/guides/port-leasing/)，已挂载的终端等待采集恢复。 |

请用 `hand channel attach` 与托管的串口交互。用其他终端程序直接打开系统端口可能干扰采集。状态不符合预期时，见[故障排查](/zh-cn/docs/guides/troubleshooting/#串口没有新日志)。
