---
title: 连接板卡
description: 连接 HANDPoly 或 Raspberry Pi Pico 2，查看板卡的硬件 ID。
sidebar:
  order: 3
---

第一次连接时，只接一块 HAND 板卡，暂时不要接目标板。使用 Raspberry Pi Pico 2 时，用 Micro USB 数据线连接电脑，直接跳到[检查连接](#检查连接)。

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

接目标板前，先确认[串口电平和接线](/zh-cn/docs/hardware/#uart-接线与电平)。图中的 `SWD` 接口用于调试和烧录。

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
