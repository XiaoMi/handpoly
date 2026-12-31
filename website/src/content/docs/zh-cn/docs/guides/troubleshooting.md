---
title: 故障排查
description: 从找不到板卡、串口没有输出、插件校验失败或烧录失败等现象定位问题。
sidebar:
  order: 5
---

[插件离线校验失败](#插件或脚本报错)时无需连接板卡。命令返回 JSON 格式的错误时，查看 `kind`、`message` 和可选的 `hint`。

## 找不到板卡

```bash
hand device list
hand device status --json
```

- **设备列表为空**。确认板卡已刷入对应的 [HAND 固件](/zh-cn/docs/getting-started/connect/#刷入-hand-固件)，使用 USB 数据线。HANDPoly 连接 `PC` 口。核对[接口](/zh-cn/docs/getting-started/connect/)和 [USB 访问权限](#检查-usb-访问权限)。
- **`reachable` 为 `false`**。查看该板卡的 `error` 字段，按提示检查控制口和设备权限。
- **`channel-not-found`**。用 `hand device list` 核对 `HW_ID`，再用 `hand channel ls` 核对通道名。
- **`channel-attribution-ambiguous`**。先只接一块板卡重试。若多个串口仍匹配同一通道，`--device` 也无法消除歧义，需检查 USB 枚举和接口配置。

## 串口没有新日志

查看 `hand channel ls` 的 `STATE` 列。

| 状态 | 下一步 |
| --- | --- |
| `capturing` | 确认目标板在输出日志，检查共地、TX/RX 方向、[电平](/zh-cn/docs/hardware/#uart-接线与电平)和波特率。烧录口与日志口可能不同。 |
| `offline` | 遇到 `channel-offline` 时，关闭直接占用串口的外部程序，再检查线缆和设备权限。`read` 仍可能返回旧数据。 |
| `lent` | 遇到 `channel-lent` 时，等待烧录器[归还端口](/zh-cn/docs/guides/port-leasing/)。已挂载的终端会自动恢复。 |

串口参数未生效时，检查[板载配置和重启条件](/zh-cn/docs/reference/plugin-manifest/#本地配置与板载配置)。

## 插件或脚本报错

先在项目目录中离线检查本地文件。

```bash
hand plugin check .hand/plugin.json
```

若校验通过但调用失败，再连接板卡查看已发布的插件包。将示例 ID 换成自己的 `HW_ID`。

```bash
hand plugin info --device 05B8FFD649769855
```

- **`config-invalid`**。检查报错中的文件路径、`model` 和脚本函数名。首次使用时先[发布插件](/zh-cn/docs/getting-started/publish-plugin/#发布到板卡)。若错误中有 Python 异常栈，从其中的脚本行开始查。
- **`hand call` 返回 `channel-client-too-slow`**。脚本加载和函数调用共享 5 秒预算。检查脚本顶层代码和函数中的阻塞等待或死循环。
- **`device setup` 返回 `device-provision-failed`**。检查板卡连接和插件写入、回读的错误信息。

## 烧录失败

`download` 返回 `device-provision-failed` 时，检查烧录器退出码和输出末尾的诊断信息。若设置了 `success`，即使退出码为 `0`，缺少指定的成功标记也会失败。烧录器失败后不会执行 `post_download`，重试前先确认目标板的电源和启动模式。

若烧录器未启动，检查镜像路径、烧录工具和 `--target`。使用板载配置时必须在命令行传入宿主机上的镜像路径。

## 守护进程无响应

运行 `hand daemon status --json`。该命令只查询状态。尚未启动服务时，返回 `running: false`、退出码为 `0` 属于正常情况。运行 `hand device list` 可按需启动服务。

每个系统用户有独立的守护进程，命令结束后仍在后台运行。状态目录在 Unix 上为 `$HOME/.local/state/hand`，在 Windows 上为 `%LOCALAPPDATA%\hand`。

若升级后需重启服务，先结束其他会话和外部烧录任务，再执行 `hand daemon stop` 和 `hand device list`。停止守护进程不会终止外部烧录器。

## 检查 USB 访问权限

在运行 `hand` 的系统中检查设备。板卡的控制口、串口桥和 SWD 调试器可能需要不同的权限。

<details>
<summary>Linux</summary>

插拔板卡，对比 `lsusb` 和 `ls -l /dev/ttyACM* /dev/ttyUSB*` 的结果。遇到 `Permission denied` 时，用 `id -nG` 检查自己是否属于对应串口的设备组（常见为 `dialout`）。由管理员按需授权，重新登录后再试。若仅 SWD 报权限错误，按烧录工具的说明安装匹配调试器的 udev 规则。避免向所有用户开放全部串口。

</details>

<details>
<summary>Windows</summary>

在设备管理器中确认 USB 设备和 COM 端口随插拔出现和消失。若出现警告标记，先检查对应设备的驱动。

</details>

<details>
<summary>macOS</summary>

在“系统信息 → USB”中确认板卡，再对比插拔前后的 `ls /dev/cu.*`。如果系统要求批准 USB 配件连接，请先允许连接。

</details>

<details>
<summary>WSL2</summary>

如果设备由 Windows 管理，在 Windows 上安装 `hand`，从 WSL2 调用 `hand.exe device list`。后续也使用 `hand.exe`，为它提供 Windows 可访问的路径。

如果要运行 Linux 版 `hand`，按 [Microsoft 的 USB 连接指南](https://learn.microsoft.com/zh-cn/windows/wsl/connect-usb)安装 usbipd-win。保持 WSL2 运行，在 PowerShell 中执行 `usbipd list`，确认板卡各 USB 设备的总线 ID。对需要透传的每个设备，用实际 ID 替换 `<BUSID>`。

```powershell
usbipd bind --busid <BUSID>
usbipd attach --wsl --busid <BUSID>
```

首次共享时用管理员权限执行 `bind`。`attach` 可在普通 PowerShell 中执行，重新插拔后需要再次执行。在 WSL2 中用 `lsusb` 验证，再按 Linux 步骤检查权限。透传期间 Windows 无法同时使用该设备。

</details>
