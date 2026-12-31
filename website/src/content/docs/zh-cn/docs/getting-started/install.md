---
title: 安装 hand
description: 使用预编译程序或从源码安装 hand 命令行工具，并验证安装结果。
sidebar:
  order: 2
---

WSL2 用户请先[选择 USB 连接方式](/zh-cn/docs/guides/troubleshooting/#检查-usb-访问权限)，在管理设备的系统中安装 `hand`。

## 使用预编译程序

在 [GitHub Releases](%REPO%/releases) 的 **Assets** 中查找与电脑的操作系统和处理器架构匹配的 `hand`。若尚无发布版本或没有匹配的文件，请[从源码安装](#从源码安装)。

下载匹配的文件。如果是压缩包，先解压。

- **Windows** — 将 `hand.exe` 放入固定目录（如 `%USERPROFILE%\bin`），在“环境变量”中把该目录添加到用户变量 `Path`。
- **Linux 和 macOS** — 将 `hand` 放入 `~/.local/bin`，确保该目录已加入 `PATH`。运行 `chmod u+x ~/.local/bin/hand` 赋予执行权限。

重新打开终端，[验证安装](#验证安装)。

## 从源码安装

先安装 Git 和 [Rust 工具链](https://rustup.rs/)。若已有[源码](%REPO%)，直接进入仓库根目录，跳过以下两行。

```bash
git clone https://github.com/XiaoMi/handpoly.git
cd handpoly
```

在仓库根目录安装命令行工具。

```bash
cargo install --path host/crates/hand --locked
```

## 验证安装

```bash
hand --version
```

看到版本号后即可[连接板卡](/zh-cn/docs/getting-started/connect/)。需要离线查阅完整的英文 CLI 手册时，可运行 `hand --skill`。

## 守护进程

`hand` 会按需启动后台服务，无需单独安装。若无法连接服务，见[守护进程无响应](/zh-cn/docs/guides/troubleshooting/#守护进程无响应)。
