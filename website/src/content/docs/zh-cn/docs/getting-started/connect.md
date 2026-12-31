---
title: 连接板卡
description: 连接 HANDPoly 或 Raspberry Pi Pico 2，查看板卡的硬件 ID。
sidebar:
  order: 3
---

第一次连接时，只接一块 HAND 板卡，暂时不要接目标板。已刷入 HAND 固件的用户可直接查看 [HANDPoly 接口](#认清-handpoly-的接口)或 [Pico 2 引脚](#pico-2-引脚)。

## 刷入 HAND 固件

按 **HAND 板卡**型号选择 UF2 文件。若 [GitHub Releases](%REPO%/releases) 中没有对应的预编译固件，可[从源码构建](/zh-cn/docs/contributing/#固件)。

| HAND 板卡 | 固件文件 |
| --- | --- |
| HANDPoly | `hand-fw-hand_rp2354b.uf2` |
| Raspberry Pi Pico 2 | `hand-fw-pico2.uf2` |

刷写会替换板卡上的原有程序，请先备份需要保留的数据。

1. 让板卡进入 BOOTSEL 模式。
   - **Pico 2** — 按住 BOOTSEL 键，接入 Micro USB 数据线后松开。
   - **HANDPoly** — 接好 [PC 口和电源](#认清-handpoly-的接口)，按对应板卡版本的说明进入 BOOTSEL 模式。
2. 将对应的 `.uf2` 文件复制到电脑上新出现的 USB 磁盘。写入期间保持连接，不要断电。
3. 等待磁盘消失、板卡重启后，[检查连接](#检查连接)。

## 认清 HANDPoly 的接口

<figure class="hand-port-map">

![HANDPoly 板卡接口示意。PC 口在三个 USB-A 口旁，5V IN 和 5V OUT 位于直流电源插座旁。](/images/hand-concept.webp)

</figure>

图中的 `UART VIO` 指串口电平跳线区。板卡布局可能因版本而异，接线时请核对实物丝印。

| 标识 | 用途 |
| --- | --- |
| `PC` | 用 USB-C 数据线连接电脑。 |
| `5V IN` | 板卡的 5 V 供电输入。请按板卡版本的供电要求接入电源，再打开电源开关。 |
| `5V OUT` | 给目标板供电的受控输出。它与 `5v` 电源轨共用开关，切勿接入电源适配器。 |
| `12V IN` | 给 12 V 输出供电的直流输入。不能用它替代 `5V IN`。 |

接目标板前，先确认[串口电平和接线](/zh-cn/docs/hardware/#uart-接线与电平)。图中的 `SWD` 接口用于调试和烧录。接好 HANDPoly 后，跳到[检查连接](#检查连接)。

## Pico 2 引脚

用 Micro USB 数据线将 Pico 2 连接到电脑。首次[检查连接](#检查连接)只需这根线。

<figure class="hand-port-map pico-2">

![Pico 2 正面，Micro USB 在右上方。上排 GP4、GP5 用于串口，下排 GP16、GP17 用于调试目标板，两组旁边各有一个 GND。](/images/pico-2.webp)

</figure>

图中 `GP` 后的数字是 GPIO 编号，表中括号内是物理脚号。接线前请断电，确认两端电平兼容。目标板需独立供电。

| Pico 2 | 目标板接线 |
| --- | --- |
| `GP4`（6） | 串口 TX 接目标板 RX，用于发送命令。 |
| `GP5`（7） | 串口 RX 接目标板 TX，用于读取日志。 |
| `GP16`（21） | 接 SWCLK，提供调试时钟。 |
| `GP17`（22） | 接 SWDIO，传输调试数据。 |
| `GND`（8/23） | 任选一脚接目标板 GND，确保两板共地。 |

**调试目标板时请接 GP16 和 GP17。** 板端标有 `DEBUG` 的三个焊盘用于调试 Pico 2 自身。GP16 和 GP17 默认用于 SWD，也可[切换为 UART0](/zh-cn/docs/hardware/#raspberry-pi-pico-2)，不影响 GP4 和 GP5 上的日志串口。

## 检查连接

```bash
hand device list
hand device status --json
```

- 在 `device list` 中找到 `ONLINE` 为 `yes` 的行，复制 `HW_ID` 列的 16 位大写十六进制硬件 ID。
- `device status` 返回的 `reachable` 为 `true` 表示板卡已响应。若找不到板卡或收不到响应，见[连接排查](/zh-cn/docs/guides/troubleshooting/#找不到板卡)。

只需看日志时，可直接[连接并读取串口](/zh-cn/docs/guides/channel-multiplexing/#查看串口日志)。

## 选择板卡

`hand device status` 默认查询所有在线板卡。只查一块时，将示例 ID 换成自己的硬件 ID。

```bash
hand device status --device 05B8FFD649769855
```

**即使只接一块板卡，`device setup` 和 `plugin info` 也必须指定 `--device`。** 插件的 `model` 用于匹配配置，不能用来选板。
