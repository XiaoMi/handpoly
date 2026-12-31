---
title: 硬件
description: 对比 HANDPoly 与 Raspberry Pi Pico 2 的串口、调试和目标板供电能力。
sidebar:
  label: 概览
  order: 1
---

## HANDPoly

:::note[官方硬件即将开源]
HANDPoly 官方硬件板即将开源，硬件设计资料与后续发布信息请关注 [HAND 代码仓库](%REPO%)。
:::

HANDPoly（`hand_rp2354b`）通过 USB-C 接入宿主机。板载 USB 2.0 高速集线器（`CUB2041`）提供控制链路、USB 烧录通路、四路串口和 SWD 调试器。

### UART 接线与电平

**先断电，再调整跳线。** 查目标板资料，确认 UART 引脚的逻辑电平。HANDPoly 每路 UART 可独立选择 1.8 V、3.3 V 或 5 V。目标板的供电电压与串口逻辑电平可能不同。

![以两端均为 3.3 V 逻辑电平的串口为例，HANDPoly 的 TX 接目标板 RX，RX 接 TX，GND 接 GND。](/images/uart-wiring.svg)

1. 按丝印找到对应 UART 的跳线组，选择与目标板相同的电平。图中 3.3 V 仅为示例，跳线位置以实物为准。软件无法读取或改变跳线设置。
2. 核实信号方向。按发送端接接收端的原则连接，并将两端 GND 相连。有些板卡按目标端信号命名，接线前先查对应版本的引脚表。
3. 确认供电来源后再上电。若目标板已独立供电，保持 HANDPoly 的供电输出断开。按下表找到对应通道，即可[查看串口日志](/zh-cn/docs/guides/channel-multiplexing/#查看串口日志)。

| 板载通道 | 信号通路 |
| --- | --- |
| `serial:0` | UART0，经 `hand.mux("uart1")` 切换，连接 MCU1 / MCU2 组。 |
| `serial:1` | UART1，经 `hand.mux("uart2")` 切换，连接 MCU3 / MCU4 组。 |
| `serial:2`、`serial:3` | UART2、UART3，直连，不经过上述切换开关。 |

前两路在 `host` 模式下连接宿主机。若烧录后没有输出，请核对目标板是否使用了单独的日志口。

### 板载资源

| 子系统 | 板载资源 | 控制方式 |
| --- | --- | --- |
| **受控输出（7 路）** | `1.8V` (1.2 A)、`3.3V` (1.2 A)、`5V` + 受控 Type-C 输出 (≤ 2 A)、`12V` (~0.5 A)、`DC1`–`DC3` 外部直通 (≤ 12 V)；每路配自恢复保险丝与 TVS | 上电默认 **OFF**；`hand.power.rail("<name>").on()` / `.off()`、`hand.power.all_off()` |
| **串口通道（5 路）** | `serial:0`–`serial:3` 经 CH344Q（跳线选 1.8 V / 3.3 V / 5 V）+ J19 上的 `swd:0` | 波特率等在 `plugin.json` 中声明；`hand.mux("uart1")` (`serial:0`) 与 `hand.mux("uart2")` (`serial:1`) 切换 `host` / `external` |
| **DUT USB 2.0** | 1× USB-A 高速直通通路，经 2:1 切换开关 | 上电默认 `host`；`hand.mux("usb").select("host" \| "external")` |
| **SWD 与 `swd:0`** | 板载 CMSIS-DAP 调试器（J19 引出 `SWCLK`、`SWDIO`、`SWO`、`nRESET`） | 上电默认 `swd`；`hand.debug.select("swd" \| "uart")` 切换 `SWCLK`/`SWDIO` |
| **导出 IO（24 个焊盘）** | 12× 3.3 V (`GPIO28–39`)、4× 固定 1.8 V (`GPIO12–15`)、8× 可做 ADC 的复用焊盘 (`GPIO40–47`) | 插件脚本中的 `machine.Pin`（`GPIO 12–15`、`20–47`） |

### 上电状态

HANDPoly 板卡上电时，所有电源开关默认关闭，USB 和 UART 通路默认连接宿主机。这些初始状态不受固件状态影响。目标板支持热插拔。

## Raspberry Pi Pico 2

刷入 `pico2` 固件后，RP2350A 通过 Micro USB 提供三个通道。Pico 2 没有受控电源输出和 USB/UART 切换开关。请为目标板单独供电。接线时可对照 [Pico 2 引脚图和物理脚号](/zh-cn/docs/getting-started/connect/#pico-2-引脚)。

| 通道 | 功能与引脚 |
| --- | --- |
| `repl:0` | MicroPython REPL 使用控制链路的流 0。 |
| `serial:0` | UART1 串口桥使用 GPIO4（TX）和 GPIO5（RX）。 |
| `swd:0` | 在 `uart` 模式下，UART0 使用 GPIO16（TX）和 GPIO17（RX）。切换到 `swd` 模式后，这两个引脚分别用作 SWCLK 和 SWDIO。 |

切换调试模式时，仍可通过 `serial:0` [查看串口日志](/zh-cn/docs/guides/channel-multiplexing/#查看串口日志)。

## 完整规范

引脚与通道映射见 [doc/hardware.md](%REPO%/blob/main/doc/hardware.md)，`hand` MicroPython 模块的接口见 [firmware/docs/hand-module.md](%REPO%/blob/main/firmware/docs/hand-module.md)。
