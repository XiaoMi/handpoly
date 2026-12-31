---
title: 发布第一个插件
description: 编写一个读取板卡型号的插件，离线校验后发布并验证调用结果。
sidebar:
  order: 4
---

插件由配置文件和在板卡上运行的 MicroPython 脚本组成。本例只读取 HAND 板卡型号，无需连接目标板，也不会切换电源或引脚。

## 创建两个文件

在空的项目目录中创建 `.hand` 文件夹。**后续命令都在项目目录下运行**，不要进入 `.hand`。

```text
my-project/
└── .hand/
    ├── plugin.json
    └── actions.py
```

`model` 是插件的产品型号，`script` 是相对于 `plugin.json` 的脚本路径。

```json title=".hand/plugin.json"
{
  "model": "bench-demo",
  "script": "actions.py"
}
```

脚本中的 `status` 函数通过 `print` 输出板卡型号。

```python title=".hand/actions.py"
import hand

def status():
    print(hand.board)
```

## 离线校验

```bash
hand plugin check .hand/plugin.json
```

确认 `model` 为 `bench-demo`，`script.path` 指向刚写好的脚本。这一步无需连接板卡，也不会执行脚本。

## 发布到板卡

![device setup 把配置和脚本写入板载插件包，call 在板卡上运行函数，download 通过宿主机上的烧录器把镜像写到目标板。](/images/plugin-flow.svg)

`device setup` 把插件写入 HAND 板卡并回读校验。图中的 DUT 是下一步要烧录的目标板。它的固件文件留在电脑上。

:::caution[发布会替换原有插件]
先停止正在运行的产品。把下列命令中的示例 ID 换成 `hand device list` 中的 `HW_ID`。若需保留原插件，先用 `hand device dump --to backup --device 05B8FFD649769855` 导出到新目录，确认备份成功后再发布。
:::

```bash
hand device setup --device 05B8FFD649769855
```

看到 `dut: bench-demo` 且发布成功后，可直接继续。本例未改变板卡的串口引脚分配，无需重启。

## 验证第一次调用

```bash
hand call status --json
```

`stdout` 中出现 `hand_rp2354b`（HANDPoly）或 `pico2`（Pico 2），就完成了首次调用。若调用失败，见[插件或脚本报错](/zh-cn/docs/guides/troubleshooting/#插件或脚本报错)。

<span id="开发时的本地覆盖"></span>

接下来可留在项目目录[修改并测试脚本](/zh-cn/docs/guides/board-scripts/)。有目标板时，也可以继续[烧录固件](/zh-cn/docs/getting-started/flash-and-watch/)。
