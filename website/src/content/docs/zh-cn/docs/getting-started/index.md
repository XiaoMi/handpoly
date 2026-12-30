---
title: 快速开始
description: 安装 hand，连接板卡，用第一个插件读出板卡型号。
sidebar:
  label: 开始前的准备
  order: 1
---

电脑运行 `hand`，**HAND 板卡**负责控制和调试，**目标板**是你要开发或烧录的设备。前三步只需电脑和 HAND 板卡。

## 前置条件

- 一台运行 Linux、Windows 10 1809 及以上版本或 macOS 的电脑，装有 Git 和 [Rust](https://rustup.rs/)。
- 已刷入 [HAND 固件](/zh-cn/docs/contributing/#固件)的 HANDPoly 或 Raspberry Pi Pico 2，以及 USB 数据线。

## 四个步骤

1. [安装 hand](/zh-cn/docs/getting-started/install/)，确认能看到版本号。
2. [连接板卡](/zh-cn/docs/getting-started/connect/)，记下硬件 ID。
3. [发布第一个插件](/zh-cn/docs/getting-started/publish-plugin/)，调用 `status` 读出板卡型号。**看到型号就完成了入门。**
4. [烧录并验证启动](/zh-cn/docs/getting-started/flash-and-watch/)（**可选**）。这一步需要目标板和对应的固件。

只想看日志？完成第二步后可直接[连接并读取串口](/zh-cn/docs/guides/channel-multiplexing/#查看串口日志)。
