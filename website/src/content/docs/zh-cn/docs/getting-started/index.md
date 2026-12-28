---
title: 快速开始
description: 准备开发环境，安装 hand，连接板卡，发布插件并烧录目标板。
sidebar:
  label: 概览
  order: 1
---

## 前置条件

- 一块已刷入 [HAND 固件](/zh-cn/docs/contributing/#固件)的板卡和一根 USB 数据线。HANDPoly 使用 USB-C，[Raspberry Pi Pico 2](/zh-cn/docs/hardware/#raspberry-pi-pico-2) 使用 Micro USB。
- 宿主机：Linux、Windows 10 1809 及以上，或 macOS。
- Rust 工具链，用于从源码安装 `hand`。

## 四个步骤

1. [从源码安装 `hand`](/zh-cn/docs/getting-started/install/)，查看内置手册。
2. [连接板卡](/zh-cn/docs/getting-started/connect/)并查看硬件 ID。
3. 将[产品插件发布到板载 Flash](/zh-cn/docs/getting-started/publish-plugin/)。
4. [烧录目标板并查看串口](/zh-cn/docs/getting-started/flash-and-watch/)。示例通过 HANDPoly 给目标板供电。

首次执行需要守护进程的命令时，`hand` 会自动启动它，无需单独安装服务。
