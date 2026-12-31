---
title: 编写板载控制脚本
description: 用 hand call 传入参数，查看板卡资源，确认脚本来自本地还是板载插件包。
sidebar:
  order: 3
---

从[第一个插件](/zh-cn/docs/getting-started/publish-plugin/)开始。`hand call` 在板卡的 MicroPython 会话中执行函数。下面的例子读取调试模式、电源开关和信号通路，运行时无需给目标板上电。

## 给函数传入参数

在项目目录中编辑 `.hand/actions.py`，保留 `plugin.json` 中已发布的 `model`。将脚本替换为以下内容。

```python title=".hand/actions.py"
import hand

def status(details=False):
    print("board", hand.board)
    print("debug", hand.debug.state())
    if details:
        for name in hand.power.names():
            print(name, hand.power.rail(name).state())
        for name in hand.mux.names():
            print(name, hand.mux(name).state())
```

```bash
hand plugin check .hand/plugin.json
hand call status
hand call status true --json
```

第一次调用只打印板卡和调试模式。第二次调用将 `true` 解析为 Python 布尔值 `True`，在 JSON 的 `stdout` 中返回详细信息。

- **HANDPoly** 还会列出各路电源开关与 `uart1`、`uart2`、`usb` 的当前通路。开关状态无法证明输出端实际有电压。
- **Pico 2** 的 `hand.power.names()` 和 `hand.mux.names()` 都返回空元组，因此只显示板卡和调试模式。

更多参数类型和各终端的引号写法见 [CLI 参考（英文）](/docs/reference/cli/)。

## 判断哪份脚本正在运行

观察 `hand call status true --json` 返回的字段。

| 字段 | 如何判断 |
| --- | --- |
| `source` | `local` 表示使用当前项目，`board` 表示使用已发布的插件包。 |
| `injected` | `true` 表示这次调用重新加载了脚本。`false` 表示复用会话中的脚本，函数仍会执行。 |
| `stdout`、`truncated` | `stdout` 收集 `print()` 输出。`truncated` 为 `true` 时只保留了部分输出。 |

修改一行 `print()` 后保存，再运行同一命令。同一会话中，脚本内容改变后会重新加载，紧接着再调用一次通常会看到 `injected: false`。此时脚本的全局变量也会保留。不要依赖它们跨重连保存。

<details>
<summary>对比本地和板载脚本（可选）</summary>

用 `hand call status --json` 比较两次输出。最初发布的 `status()` 不带参数，所以两次都省略 `true`。

1. 在项目目录运行，`source` 应为 `local`。
2. 另开终端，在没有 `.hand/plugin.json` 的目录运行，`source` 应为 `board`。
3. 回到原终端，在项目目录中继续操作。

</details>

## 什么时候要重新发布

要让其他电脑也能调用新函数，或让新的串口参数生效，请[重新发布插件](/zh-cn/docs/getting-started/publish-plugin/#发布到板卡)。若本地配置无法使用，见[配置选择规则](/zh-cn/docs/reference/plugin-manifest/#本地配置与板载配置)。

[板载模块手册](%REPO%/blob/main/firmware/docs/hand-module.md)列出了可用的电源和切换接口。需要在烧录前后自动执行函数时，在[烧录目标](/zh-cn/docs/reference/plugin-manifest/#烧录目标)中明确指定钩子。
