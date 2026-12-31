---
title: 烧录与查看串口
description: 用 probe-rs 通过 SWD 给独立供电的目标板写入固件，验证启动结果。
sidebar:
  label: 烧录目标板（可选）
  order: 5
---

本例通过 SWD 调试接口给**独立供电的目标板**烧录固件。入门插件只定义了 `status`，请跳过官网示例中的 `hand call power_on`。只看日志可直接前往[串口指南](/zh-cn/docs/guides/channel-multiplexing/#查看串口日志)。

## 准备目标板和镜像

1. 准备为目标芯片编译的固件文件（ELF），[安装 probe-rs](https://probe.rs/docs/getting-started/installation/)，运行 `probe-rs --version` 确认安装成功。
2. **先断电**，核对[引脚和电平](/zh-cn/docs/hardware/)，连接 SWCLK、SWDIO 和 GND。HANDPoly 使用 J19，[Pico 2](/zh-cn/docs/getting-started/connect/#pico-2-引脚) 使用 GPIO16（SWCLK）和 GPIO17（SWDIO）。调试引脚需处于 `swd` 模式。
3. 如需启动日志，另将目标板的日志串口（UART）接到 `serial:0`。两板共地，保持 HANDPoly 的供电输出断开，核对接线后再上电。

## 添加 SWD 烧录目标

在[第一个插件](/zh-cn/docs/getting-started/publish-plugin/)的项目目录中操作。

1. 保留 `actions.py`，把 `.hand/plugin.json` 换成 [SWD 配置示例](/zh-cn/docs/reference/plugin-manifest/#swd-配置示例)。
2. 用 `probe-rs chip list` 查找实际芯片名，替换 `--chip` 后的值。若接了日志串口，让 `baud_rate` 与其波特率一致。
3. 校验配置。这一步不会运行烧录器或检查镜像。

```bash
hand plugin check .hand/plugin.json
```

`model` 与板载插件一致时，新的 `swd` 目标在项目目录中即可使用。串口别名或波特率的改动需[重新发布](/zh-cn/docs/getting-started/publish-plugin/#发布到板卡)才生效。

:::caution[烧录会改写目标芯片的 Flash]
只连接本次使用的板卡和调试器。确认芯片型号、供电和镜像无误，将示例路径换成实际 ELF 文件路径。
:::

```bash
hand download build/firmware.elf --target swd
```

## 确认新固件启动

若[烧录失败](/zh-cn/docs/guides/troubleshooting/#烧录失败)，先检查错误信息。成功后按目标板要求复位或重新上电。

- 接了串口时，[读取日志](/zh-cn/docs/guides/channel-multiplexing/#查看串口日志)，核对新版本号或新增的启动标记，避免误读旧日志。
- 未接串口时，检查新固件的预期行为，例如指示灯是否按新设定闪烁。
