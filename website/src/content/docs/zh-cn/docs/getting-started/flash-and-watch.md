---
title: 烧录与查看串口
description: 给目标板上电，烧录固件，查看最近的串口日志或实时输出。
sidebar:
  order: 5
---

本例使用 HANDPoly 板卡。插件中定义了 `power_on` 函数和名为 `swd` 的烧录目标。

如果使用 Raspberry Pi Pico 2，请为目标板单独供电，跳过 `hand call power_on`，并选择不依赖 HANDPoly 电源控制钩子的烧录目标。

```bash
# 调用板载插件脚本中定义的 Python 函数
hand call power_on

# 执行声明的烧录目标（pre_download -> 烧录器 -> post_download）
hand download build/firmware.elf --target swd

# 在不打扰任何已打开终端的情况下读取最近的串口输出
hand channel read serial:0 --tail 8k

# 或者以 Raw 终端模式实时挂载（Ctrl-A Ctrl-C 退出挂载）
hand channel attach serial:0 --tail 2k --record boot.log
```

- `hand call` 在板卡的常驻 REPL 会话中调用函数。每个位置参数都会被解析为布尔值、`null`、数字或字符串。
- `hand download` 在烧录期间独占板卡。如果烧录目标指定了通道，还会独占该通道。目标中配置的 `pre_download` 和 `post_download` 钩子分别在烧录前后执行。
- `hand channel read` 不会清除缓冲区中的数据。如果期间没有新数据到达，重复执行同一条命令会得到相同的结果。
- `hand channel attach` 将终端连接到通道。烧录器占用该通道时，终端暂停显示输出，但保持连接。守护进程恢复采集后，终端会自动继续显示数据。
