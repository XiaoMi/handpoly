---
title: 产品插件文档
description: 在 .hand/plugin.json 中配置板卡通道、MicroPython 脚本和烧录目标。
sidebar:
  order: 3
---

在产品插件配置文件 `.hand/plugin.json` 中，可以指定板卡上运行的 MicroPython 脚本，设置通道别名和波特率，并定义烧录目标。

```json
{
  "version": "1.0",
  "model": "smart-lock",
  "script": "actions.py",
  "channels": [
    { "channel": "serial:0", "alias": "log", "baud_rate": 921600 }
  ],
  "download": {
    "targets": [
      {
        "name": "swd",
        "command": ["probe-rs", "download", "--chip", "STM32F401RETx", "{image}"],
        "image": "build/app.elf",
        "pre_download": "power_on",
        "post_download": "power_cycle"
      }
    ]
  }
}
```

## 校验、发布、导出

| 命令 | 作用 |
| --- | --- |
| `hand plugin check .hand/plugin.json` | 离线校验配置，无需连接板卡或启动守护进程，不写入文件。 |
| `hand device setup --device <HW_ID>` | 构建插件包，写入板卡的 `/product/plugin.pkg`，再回读并逐字节比对。 |
| `hand device dump --to <DIR>` | 将板载插件包中的配置导出到 `<DIR>/plugin.json`，另存脚本文件。两个文件都保留原始字节。 |
| `hand plugin info --device <HW_ID>` | 查看指定板卡上插件包的结构，不执行脚本。 |

## 哪份文档生效

- `hand call` 和 `hand download` 默认使用板卡上已发布的插件包（`source: board`）。
- 如果当前工作目录下有 `.hand/plugin.json`，且其中的 `model` 与板载插件包一致，这两个命令会改用本地配置（`source: local`）。
- 如果本地配置无效或型号不匹配，命令会报错，不会改用板载配置。
- 通道命令始终使用板卡上已发布的插件包。

完整的插件规范见 [openspec/specs/product-plugin/spec.md](%REPO%/blob/main/openspec/specs/product-plugin/spec.md)。
