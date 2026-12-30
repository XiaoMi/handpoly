---
title: 产品插件文档
description: 在 .hand/plugin.json 中配置板卡通道、MicroPython 脚本和烧录目标。
sidebar:
  order: 3
---

## SWD 配置示例

下面的配置在[第一个插件](/zh-cn/docs/getting-started/publish-plugin/)上增加了日志通道别名和一个 SWD 烧录目标。配套的 `actions.py` 保持不变。

```json title=".hand/plugin.json"
{
  "model": "bench-demo",
  "script": "actions.py",
  "channels": [
    { "channel": "serial:0", "alias": "log", "baud_rate": 115200 }
  ],
  "download": {
    "targets": [
      {
        "name": "swd",
        "command": ["probe-rs", "download", "--chip", "STM32F401RETx", "{image}"]
      }
    ]
  }
}
```

## 常用字段

| 字段 | 用途 |
| --- | --- |
| `model` | 必填，非空且不含空白。用来匹配项目与板载插件。选择具体板卡用设备列表中的 `HW_ID`。 |
| `script` | 必填，相对于 `plugin.json` 的单个 UTF-8 脚本路径。不要依赖同目录下的其他 Python 文件。 |
| `channels` | 可选，每个通道只配置一次。`alias` 在插件内必须唯一，`baud_rate` 应与目标板一致，`line_ending` 控制发送文本时追加的行结束符。 |
| `download.targets` | 需要烧录时声明一个或多个目标。名称必须唯一。存在多个目标时用 `--target` 指定。 |

## 烧录目标

- `command` 是参数数组，第一项为宿主机上的烧录程序。`{image}` 会替换为镜像的绝对路径。可在后续参数中用 `{tool_dir}` 引用程序所在目录。
- `image` 可指定相对于 `plugin.json` 的默认镜像路径。命令行传入的镜像优先。使用板载配置时必须显式传入镜像。
- `channel` 指定要借用的串口。串口烧录器可以用 `{port}`、`{baud_rate}` 获取系统端口和波特率。上面的 SWD 示例省略了 `channel`，因此不能使用这两个占位符。[端口租借](/zh-cn/docs/guides/port-leasing/#不占用通道的烧录)期间仍可采集串口日志。
- `pre_download` 和 `post_download` 分别指定烧录前、成功后运行的[板载函数](/zh-cn/docs/guides/board-scripts/)。如需配置成功标记，请参阅 [CLI 参考（英文）](/docs/reference/cli/)中的 `success`。

## 校验、发布、导出

| 命令 | 作用 |
| --- | --- |
| `hand plugin check .hand/plugin.json` | 离线校验配置，无需连接板卡或启动守护进程，不写入文件。 |
| `hand device setup --device <HW_ID>` | 构建插件包，写入板卡的 `/product/plugin.pkg`，再回读并逐字节比对。 |
| `hand device dump --to <DIR>` | 将板载插件包中的配置导出到 `<DIR>/plugin.json`，另存脚本文件。两个文件都保留原始字节。 |
| `hand plugin info --device <HW_ID>` | 查看指定板卡上插件包的结构，不执行脚本。 |

<span id="哪份文档生效"></span>

## 本地配置与板载配置

- `hand call` 和 `hand download` 默认使用板卡上已发布的插件包（`source: board`）。
- 如果当前工作目录下有 `.hand/plugin.json`，且其中的 `model` 与板载插件包一致，这两个命令会改用本地配置（`source: local`）。
- 如果本地配置无效或型号不匹配，命令会报错，不会改用板载配置。
- `hand channel` 读取板卡上已发布的通道设置。未配置时使用内置默认值。只修改本地文件不会改变串口参数，需要[重新发布](/zh-cn/docs/getting-started/publish-plugin/#发布到板卡)。

若通过 `carriers` 新增或修改由板卡引脚提供的串口（`device` 为 `board`），发布后还需重启板卡。单独修改波特率或别名无需重启。

完整的插件规范见 [openspec/specs/product-plugin/spec.md](%REPO%/blob/main/openspec/specs/product-plugin/spec.md)。
