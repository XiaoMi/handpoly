---
title: 参与开发
description: 查看仓库结构和项目规范，运行宿主机检查，构建板卡固件。
sidebar:
  label: 概览
  order: 1
---

## 仓库结构

- `host/crates/`：Rust 工作区，包含 `hand`、`hand-daemon`、`hand-control-link`、`hand-contracts`、`hand-test-support`。
- `firmware/` 存放 HANDPoly 和 Raspberry Pi Pico 2 的固件（C、FreeRTOS、TinyUSB、CMSIS-DAP、MicroPython）。子模块位于 `firmware/lib/`。
- `openspec/` 存放行为规范（`openspec/specs/`）和控制链路测试用的标准字节序列（`openspec/fixtures/`）。
- `doc/`：架构、硬件与测试文档。
- `website/`：本站点。

## 宿主机工作区

每次克隆仓库后，运行一次以下命令以启用 Git 钩子。

```bash
git config core.hooksPath .githooks
```

在仓库根目录运行以下检查。

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps --document-private-items
```

在 Linux 上运行测试时，请设置 `TMPDIR=/tmp`，以免守护进程测试使用的临时套接字路径超出系统长度限制。

## 固件

```bash
git submodule update --init firmware/lib/pico-sdk firmware/lib/FreeRTOS-Kernel \
  firmware/lib/micropython firmware/lib/qcbor firmware/lib/debugprobe
git -C firmware/lib/pico-sdk submodule update --init lib/tinyusb
```

根据板卡选择下方对应的命令。烧录时可使用 `picotool` 2.3.0 或更高版本，也可让板卡进入 BOOTSEL 模式后将 UF2 文件复制到板卡。

### HANDPoly

```bash
cmake -S firmware -B build/hand_rp2354b -DPICO_BOARD=hand_rp2354b && cmake --build build/hand_rp2354b -j
picotool load -f -x build/hand_rp2354b/hand-fw-hand_rp2354b.uf2
```

### Raspberry Pi Pico 2

```bash
cmake -S firmware -B build/pico2 -DPICO_BOARD=pico2 && cmake --build build/pico2 -j
picotool load -f -x build/pico2/hand-fw-pico2.uf2
```

## 契约

开发时请遵循 `openspec/specs/` 中的行为规范。控制链路的协议格式和测试数据也在 OpenSpec 中维护。有关测试和设计的详细说明，请参阅 [doc/testing.md](%REPO%/blob/main/doc/testing.md) 和 [doc/design.md](%REPO%/blob/main/doc/design.md)。

## 本站点

网站源文件在 `website/` 目录下，使用 Astro 构建，文档部分使用 Starlight。运行以下命令可在本地预览网站。

```bash
cd website
npm install
npm run dev      # http://localhost:4321/
```

`npm run build` 会根据 `host/crates/hand/src/skill.md` 重新生成 CLI 参考页，并检查所有站内链接。本地构建默认使用根路径。Pages 工作流通过 `BASE_PATH=/handpoly` 设置项目子路径。

编辑文档时请遵循以下约定。

- 站内链接省略项目路径前缀，例如 `[安装](/zh-cn/docs/getting-started/install/)`。
- 链接到仓库文件时，用 `%REPO%` 代表仓库地址，例如 `[doc/hardware.md](%REPO%/blob/main/doc/hardware.md)`。
- 中文页面放在 `src/content/docs/zh-cn/docs/`，文件名与对应的英文页面保持一致。缺少翻译时，网站会显示英文页面。
