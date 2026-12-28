---
title: HANDPoly 文档
description: 安装 hand，连接板卡并发布插件，让编程智能体或 CI 任务控制硬件。
---

**HANDPoly**（Hardware Automation aNd Debugger）在文档和代码仓库中简称为 **HAND**，命令行工具为 `hand`。

HAND 守护进程运行在宿主机上，与 HANDPoly 板卡或 Raspberry Pi Pico 2 通信。两款板卡都支持读取串口日志和 SWD 调试。HANDPoly 板卡还可以控制目标板供电，切换 USB 和 UART 通路。

## 从这里开始

| 你想做什么 | 前往 |
| --- | --- |
| 安装 `hand` 并连接板卡 | [快速开始](/zh-cn/docs/getting-started/) |
| 让终端与智能体共用一个串口 | [串口通道复用](/zh-cn/docs/guides/channel-multiplexing/) |
| 保持终端连接的同时烧录目标板 | [端口租借](/zh-cn/docs/guides/port-leasing/) |
| 查询命令、参数和输出格式 | [CLI 参考](/docs/reference/cli/) |
| 把目标板接到板卡上 | [硬件](/zh-cn/docs/hardware/) |
| 构建并验证项目 | [参与开发](/zh-cn/docs/contributing/) |

## HAND 的组成

- **板卡**运行 MicroPython，驱动 GPIO，并响应控制链路上的命令。
- **守护进程**管理串口和控制链路，为每个通道分配独立的环形缓冲区，保存最近收到的数据。
- **`hand`** 是命令行客户端，负责向守护进程发送请求，输出结果后退出。

运行 `hand --skill` 即可离线查看完整的 CLI 手册，无需启动守护进程或连接板卡。
