---
title: HANDPoly 文档
description: 安装 hand，连接板卡并发布插件，让编程智能体或 CI 任务控制硬件。
---

**HANDPoly**（Hardware Automation aNd Debugger）在文档和代码仓库中简称为 **HAND**，命令行工具为 `hand`。

HAND 守护进程运行在电脑上，与 HANDPoly 板卡或 Raspberry Pi Pico 2 通信。两款板卡都能读取串口日志，通过 SWD 接口调试和烧录目标板。HANDPoly 板卡还可以控制目标板供电，切换 USB 和 UART 通路。

## 从这里开始

| 你想做什么 | 前往 |
| --- | --- |
| 安装 `hand` 并连接板卡 | [快速开始](/zh-cn/docs/getting-started/) |
| 核对接口、电平和接线 | [硬件](/zh-cn/docs/hardware/) |
| 读取日志或让多个终端共用串口 | [查看与共用串口](/zh-cn/docs/guides/channel-multiplexing/#查看串口日志) |
| 在板卡上调用 MicroPython 函数 | [编写板载控制脚本](/zh-cn/docs/guides/board-scripts/) |
| 给目标板写入固件 | [烧录与查看串口](/zh-cn/docs/getting-started/flash-and-watch/) |
| 查询命令、参数和输出格式 | [CLI 参考（英文）](/docs/reference/cli/) |
| 排查找不到板卡、烧录失败等问题 | [故障排查](/zh-cn/docs/guides/troubleshooting/) |
| 构建并验证项目 | [参与开发](/zh-cn/docs/contributing/) |

## HAND 的组成

- **板卡**运行 MicroPython，驱动 GPIO，并响应控制链路上的命令。
- **守护进程**管理串口和控制链路，为每个通道分配独立的环形缓冲区，保存最近收到的数据。
- **`hand`** 是命令行客户端，负责向守护进程发送请求，输出结果后退出。

运行 `hand --skill` 即可离线查看完整的 CLI 手册，无需启动守护进程或连接板卡。
