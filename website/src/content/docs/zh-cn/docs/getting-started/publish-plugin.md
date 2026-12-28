---
title: 发布产品插件
description: 离线校验插件配置，将插件包写入板载 Flash。
sidebar:
  order: 4
---

插件配置文件 `.hand/plugin.json` 指定了板卡上运行的 MicroPython 脚本、各通道的别名和波特率，以及烧录目标。发布前，先在本地校验配置。

```bash
hand plugin check .hand/plugin.json
```

`plugin check` 可离线运行，无需连接板卡或启动守护进程，也不会写入文件。

替换插件包前，请先停止正在运行的产品。发布时，将示例中的硬件 ID 换成 `hand device list` 列出的板卡 ID。

```bash
hand device setup --device 05B8FFD649769855
```

`device setup` 会校验硬件 ID、配置文件和生成的插件包。校验通过后，命令将插件包写入指定板卡的 `/product/plugin.pkg`，再读回文件，与原包逐字节比对。

插件配置随插件包一起保存在板卡上，宿主机不会生成本地绑定文件。将板卡连接到其他电脑或 CI 节点后，仍可使用原有的通道别名、波特率和控制函数。

## 开发时的本地覆盖

修改配置后，可以直接用 `hand call` 和 `hand download` 测试，无需重新运行 `device setup`。如果当前工作目录下有 `.hand/plugin.json`，且其中的 `model` 与板载插件包一致，这两个命令就会使用本地配置（`source: local`）。如果本地配置无效或型号不匹配，命令会报错，不会改用板载配置。
