---
title: 安装 hand
description: 从 GitHub 获取源码，安装并验证 hand 命令行工具。
sidebar:
  order: 2
---

安装需要 Git 和 [Rust 工具链](https://rustup.rs/)。WSL2 用户请先[选择 USB 连接方式](/zh-cn/docs/guides/troubleshooting/#检查-usb-访问权限)，在管理设备的系统中安装 `hand`。

获取 [HANDPoly 源码](%REPO%)。已有仓库可跳过这两行。

```bash
git clone https://github.com/XiaoMi/handpoly.git
cd handpoly
```

在仓库根目录安装并查看版本号。

```bash
cargo install --path host/crates/hand --locked
hand --version
```

看到版本号后即可[连接板卡](/zh-cn/docs/getting-started/connect/)。需要离线查阅完整的英文 CLI 手册时，可运行 `hand --skill`。

## 守护进程

`hand` 会按需启动后台服务，无需单独安装。若无法连接服务，见[守护进程无响应](/zh-cn/docs/guides/troubleshooting/#守护进程无响应)。
