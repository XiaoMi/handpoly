<div align="center">

# HANDPoly

**Hardware Automation aNd Debugger** — 为 AI 编程智能体与 CI 注入操作真实硬件的双手。

[**快速开始**](#快速开始) &nbsp;&bull;&nbsp; [**为什么需要 HAND**](#为什么需要-hand) &nbsp;&bull;&nbsp; [**核心特性**](#核心特性) &nbsp;&bull;&nbsp; [**硬件速览**](#硬件速览) &nbsp;&bull;&nbsp; [**常见问题**](#faq) &nbsp;&bull;&nbsp; [**文档导航**](#文档导航)

**语言 / Language:** [**English**](README.md) &nbsp;|&nbsp; [**简体中文**](README.zh-CN.md)

![Host platforms](https://img.shields.io/badge/host-Linux%20%7C%20Windows%20%7C%20macOS-0a7ea4?style=flat)
![Board MCU](https://img.shields.io/badge/board-RP2354B%20%2B%20MicroPython-2ea44f?style=flat)
![Contracts](https://img.shields.io/badge/contracts-OpenSpec-6f42c1?style=flat)

**HANDPoly（Hardware Automation aNd Debugger）在下文与代码仓库中简称为 HAND（命令行工具为 `hand`）。**

</div>

---

## 为什么需要 HAND

写固件、编译、看报错再改——这个闭环 AI 编程智能体已经能自己跑完。**但只要代码碰到真实的开发板，闭环就断了：**

- **拔插一次线，串口名全变了。** 换个 Hub 或转接头，`COM5` 变成 `COM12`，`/dev/ttyUSB0` 变成 `/dev/ttyUSB2`，写好的脚本和烧录命令随之失效。
- **一个串口同一时刻只能被一个进程打开。** 开着串口终端看日志，烧录器或智能体就报 `Port busy`；关掉终端去烧录，复位后最关键的前 200 ms 启动日志又丢了。
- **设备配置被困在单台电脑上。** 哪个口是启动串口、波特率多少、哪根引脚控制复位或 `BOOT0`——把板子挪到同事工位或接入 CI 节点，就得从头配一遍。
- **跳线和上下电依然要靠人手。** 拨动启动跳线、给死机的目标板断电重启、切换 USB/UART 通路，都会打断本来可以无人值守的调试流程。

**HAND 把这个闭环接上了。** 它将一块手机大小、单根 USB-C 线连接的控制板，与宿主机上的常驻守护进程和面向智能体的 CLI（`hand`）融为一体：

- **像 `tmux` 一样和智能体共用串口。** 你可以一直挂着实时终端看输出，智能体同时在同一通道上读取历史日志或发送指令；外部烧录器借用端口时，你的终端会自动原地暂停并在烧录结束后无缝恢复。
- **再也不用追着变化的 `COM` / `ttyUSB` 编号跑。** 每块板卡拥有固定的 16 位十六进制 `hw_id` 与固定通道名（`serial:0`–`serial:3`、`swd:0`）及自定义别名，怎么插拔都不影响命令。
- **配置直接跟着板子走。** 把产品配置与 MicroPython 控制脚本一次发布到板载 Flash（`/product/plugin.pkg`），之后插到任何 Linux、Windows 或 macOS 机器上都能即插即用。
- **一根 USB-C 线替代满桌转接器与跳线。** 受控电源轨、多路串口、USB/UART 切换开关、CMSIS-DAP SWD 调试器与导出 GPIO 全部由板载 MicroPython 直接驱动。
- **原生为 AI 智能体打造。** 一条 `hand --skill` 命令即可离线输出完整操作手册，所有命令严格保持干净的 `stdout` 载荷与结构化 `--json` 输出。

---

## 快速开始

1. **从源码安装 `hand`**（支持 Linux、Windows 10 1809+、macOS）：

   ```bash
   cargo install --path host/crates/hand --locked
   ```

   让智能体驱动 HAND？一行命令即可离线打印内置手册：

   ```bash
   hand --skill
   ```

2. **用一根 USB-C 线连接板卡并发现设备。** 守护进程会在首次需要时自动在后台启动：

   ```bash
   hand device list
   hand device status --json
   ```

3. **把产品插件发布到板卡。** 离线校验项目中的 `.hand/plugin.json` 与 MicroPython 脚本，然后写入板载 Flash（请先停掉正在运行的产品）：

   ```bash
   hand plugin check .hand/plugin.json
   hand device setup --device 05B8FFD649769855
   ```

   当主机只连接了一块板卡时，下面的命令都可以省略 `--device`。

4. **给目标板上电、烧录并查看串口：**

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

---

## 核心特性

<table>
<tr>
<td width="50%" valign="middle">

### `tmux` 式的串口通道复用

常驻守护进程统一持有所有串口，即使没有打开任何终端，也会在后台把每个通道的数据录进环形缓冲区。抓取是尽力而为的：环形缓冲区容量有限，数据可能丢失，`--record` 录制成功也不代表数据完整。

你可以一直挂在 Raw 终端模式下（`Ctrl-A Ctrl-C` 退出），同时让智能体在同一端口上非破坏性地读取历史输出（`hand channel read`）或下发指令（`hand channel send`）。

[通道契约 →](openspec/specs/channel-management/spec.md)

</td>
<td width="50%">

```bash
# 终端 1：以 Raw 模式挂载，并录制收到的字节
$ hand channel attach serial:0 --tail 1k --record run.bin
[00:00.012] Booting lock-fw v2.4.0...
[00:00.045] Ready. Type 'help' for commands.

# 终端 2：智能体在不挤掉终端 1 的前提下写入并读回
$ hand channel send serial:0 "status" --json
{"dut":"lock","channel":"serial:0","sent":7}

$ hand channel read serial:0 --tail 256
[00:00.012] Booting lock-fw v2.4.0...
[00:00.045] Ready. Type 'help' for commands.
status
OK: state=UNLOCKED vbat=3310mV
```

</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 烧录时无缝租借端口

外部烧录工具（`esptool`、`stm32flash`、`probe-rs`）需要独占串口或调试器。

`hand download` 会租借板卡与通道、定下镜像、依次运行 `pre_download`、启动烧录器、运行 `post_download`，并在任意退出路径上归还租借。此时已打开的 `hand channel attach` 会原地暂停，抓包恢复后自动继续输出。

[烧录契约 →](openspec/specs/product-plugin/spec.md)

</td>
<td width="50%">

```bash
$ hand download firmware.bin --target uart-isp --json
{
  "dut": "lock",
  "hw_id": "05B8FFD649769855",
  "target": "uart-isp",
  "channel": "serial:0",
  "port": "/dev/ttyACM3",
  "image": "/work/lock/firmware.bin",
  "pre_download": "enter_bootloader",
  "post_download": "boot_normal",
  "exit_code": 0,
  "stdout": "Wrote 65536 bytes (100%)\n",
  "stderr": ""
}

# 仍然挂着的那个终端，在 stderr 上看到：
2026-11-09T08:12:31Z serial:0 lent to download; waiting for the lease to end (Ctrl-A Ctrl-C detaches)
2026-11-09T08:12:47Z serial:0 lease ended; waiting for capture to resume automatically
2026-11-09T08:12:49Z serial:0 capture resumed
```

</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 板载产品插件包

`hand device setup` 将 `plugin.json` 与脚本打包为标准 `HPKG` 格式，写入板载 Flash 的 `/product/plugin.pkg` 并回读校验。setup 成功只说明插件包已写入并校验通过，并不代表新通道已经可用：新增或修改 `board` 载具后必须重启板子才会生效，setup 也会在 `stderr` 上提示这一点。如果重启后固件拒绝了该载具，需要文档的命令会以 `config-invalid` 失败，并给出文档、通道和板端原因：修正载具或资源冲突后，重新执行 `hand device setup` 发布修正后的插件包，然后重启板子。

把板子换到另一台电脑或 CI 节点上，它自带通道别名、波特率与控制函数（`source: board`）；开发时仓库下的本地 `.hand/plugin.json` 则可直接覆盖生效（`source: local`）。随时可用 `hand device dump` 将板载包逐字节导出。

[产品插件包规范 →](openspec/specs/product-plugin/spec.md)

</td>
<td width="50%">

```json
// .hand/plugin.json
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

</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 用 MicroPython 编程控制硬件

插件脚本直接操作具名电源轨与切换开关，无需记忆底层引脚号：`hand.power`、`hand.debug`、`hand.mux("uart1")`、`hand.mux("uart2")`、`hand.mux("usb")` 以及 `machine.Pin`。

`hand call <FUNCTION> [ARGS]...` 会将位置参数自动判定为布尔值、`null`、数字或字符串，在板卡持久化的 REPL 会话中安全调用目标函数。

[`hand` 模块文档 →](firmware/docs/hand-module.md)

</td>
<td width="50%">

```python
# actions.py：运行在板载 RP2354B 上
import time
import hand

def power_on():
    hand.mux("usb").select("host")
    hand.mux("uart1").select("host")
    hand.power.rail("3v3").on()
    hand.power.rail("5v").on()
    return hand.power.rail("3v3").state()

def set_boot_mode(isp, delay_ms):
    hand.power.rail("3v3").off()
    time.sleep_ms(delay_ms)
    hand.power.rail("3v3").on()
    return "isp=%s" % isp
```

```bash
$ hand call set_boot_mode true 50 --json
{"hw_id":"05B8FFD649769855","function":"set_boot_mode","source":"board","document":"/product/plugin.pkg","script":"/product/plugin.pkg","stdout":"'isp=True'\n","truncated":false,"injected":false}
```

</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 面向智能体的 CLI 契约

离线运行 `hand --skill`，任何编程智能体都能一次性获取随构建固化的完整操作手册。

所有命令保持 `stdout` 仅输出有效载荷，支持 `--json` 单对象输出（`attach --json` 按行输出 JSONL），并在执行失败时向 `stderr` 输出单行结构化 `kind`/`message`/`hint` JSON 对象。

[手册契约 →](openspec/specs/skill-manual/spec.md)

</td>
<td width="50%">

```bash
# 打印完整的智能体手册（离线，无守护进程，无板卡）
$ hand --skill

# 纯观察：stdout 输出一个 JSON 对象，未运行时退出码依然是 0
$ hand daemon status --json
{"running":false,"pid":null,"started_at":null,"endpoint":null,"protocol":null,"connections":null}

# stderr 上一个结构化错误，stdout 为空，退出码 1
$ hand daemon stop
{"kind":"daemon-not-running","message":"no daemon is running at /run/user/1000/hand-1000/daemon.sock","hint":"start one with `hand daemon start`"}
```

</td>
</tr>
</table>

---

## 硬件速览

单块手机大小的板卡通过一根 USB-C 线接入宿主机，经板载 USB 2.0 高速 Hub（`CUB2041`）同时暴露控制链路、USB 烧录通路、四路串口与 SWD 调试器：

```text
Host PC ──(one USB-C)──► USB 2.0 HS hub ──┬──► CH344Q ───────► serial:0 - serial:3   4 native UARTs
                                          │                    └─ groups 1 and 2 switch through an SPDT per line
                                          ├──► USB 2.0 mux ──► DUT USB-A             host / product-internal
                                          ├──► RP2354B ──────► control link + MicroPython REPL
                                          │                   ► CMSIS-DAP SWD, and swd:0 on J19
                                          │                   ► 7 switched outputs
                                          └──► expansion USB-A
```

| 子系统 | 板载资源 | 控制方式 |
|---|---|---|
| **受控输出（7 路）** | `1.8V` (1.2 A)、`3.3V` (1.2 A)、`5V` + 受控 Type-C 输出 (≤ 2 A)、`12V` (~0.5 A)、`DC1`–`DC3` 外部直通 (≤ 12 V)；每路配自恢复保险丝与 TVS | 上电默认 **OFF**；`hand.power.rail("<name>").on()` / `.off()`、`hand.power.all_off()` |
| **串口通道（5 路）** | `serial:0`–`serial:3` 经 CH344Q（跳线选 1.8 V / 3.3 V / 5 V）+ J19 上的 `swd:0` | 波特率等在 `plugin.json` 中声明；`hand.mux("uart1")` (`serial:0`) 与 `hand.mux("uart2")` (`serial:1`) 切换 `host` / `external` |
| **DUT USB 2.0** | 1× USB-A 高速直通通路，经 2:1 切换开关 | 上电默认 `host`；`hand.mux("usb").select("host" \| "external")` |
| **SWD 与 `swd:0`** | 板载 CMSIS-DAP 调试器（J19 引出 `SWCLK`、`SWDIO`、`SWO`、`nRESET`） | 上电默认 `swd`；`hand.debug.select("swd" \| "uart")` 切换 `SWCLK`/`SWDIO` |
| **导出 IO（24 个焊盘）** | 12× 3.3 V (`GPIO28–39`)、4× 固定 1.8 V (`GPIO12–15`)、8× 可做 ADC 的复用焊盘 (`GPIO40–47`) | 插件脚本中的 `machine.Pin`（`GPIO 12–15`、`20–47`） |

完整引脚表、网络映射与电气规格见 **[`doc/hardware.md`](doc/hardware.md)**。

---

<a id="faq"></a>
<details>
<summary><strong>常见问题 (FAQ)</strong></summary>
<br />

<details>
<summary>AI 编程智能体怎么学会使用 HAND？</summary>
<br />

让它运行 `hand --skill`。手册直接编译在二进制内，无需守护进程或硬件即可输出所有命令分组、参数与输出契约。执行 `hand --help` 也会在 `Hardware Automation aNd Debugger` 标语正下方、`Usage:` 上方直接给出让 AI 智能体先运行 `hand --skill` 的指引。

</details>

<details>
<summary>板卡上的插件包和本地的 <code>.hand/plugin.json</code> 哪个优先？</summary>
<br />

对于 `hand call` 与 `hand download`：
- 若当前目录下有 `.hand/plugin.json` 且其 `model` 与板载包一致，HAND 使用本地文件（`source: local`），方便你在仓库里直接改脚本或烧录目标，无需每次重跑 `hand device setup`。
- 若当前目录下没有 `.hand/plugin.json`，HAND 使用板载 `/product/plugin.pkg`（`source: board`）。由于板载包不存储固件镜像，此时执行 `hand download` 需要显式传入 `<IMAGE>` 路径。
- 若本地 `.hand/plugin.json` 不合法或 `model` 不一致，HAND 会直接拒绝执行，不会静默回退。
- 通道命令（`ls`、`read`、`send`、`attach`）始终读取板卡上已发布的包。

</details>

<details>
<summary><code>hand download</code> 运行时，已经打开的 <code>hand channel attach</code> 会怎样？</summary>
<br />

它会原地暂停，而不是断开。通道借给烧录器期间，`hand channel attach` 会在 `stderr` 打印带时间戳的 `lent` / `released` / `resumed` 状态行，并丢弃暂停期间按下的按键（提示一次警告）。抓包恢复后，原连接直接继续输出，不重复回放 `--tail`，也不截断 `--record` 文件。

</details>

<details>
<summary><code>hand download</code> 能跑不占用串口的 SWD 烧录器吗？</summary>
<br />

可以。在烧录目标中省略 `channel` 字段即可（如上文 `probe-rs` 示例）：HAND 依然持有该板卡的烧录租借以独占执行 `pre_download` 与 `post_download` 上下电钩子，同时让所有 UART 保持正常抓包，报告中的 `channel` 与 `port` 为 `null`（文本模式为 `-`）。

</details>

<details>
<summary><code>hand call &lt;FUNCTION&gt; [ARGS]...</code> 的参数怎么判定类型与加引号？</summary>
<br />

位置参数按固定顺序判定：`true`/`True` 与 `false`/`False`（布尔）、`null`/`None`（`null`）、`"..."`（JSON 字符串字面量）、`0x` 十六进制整数、十进制整数、浮点数，其余原样作为字符串。十进制负数（`-5`、`-0.25`、`-1e3`）可直接传入；形似选项的参数（`--device`、`-v`、`-1e-3`）前需加 `--`。若要把形似数字的参数强制作为字符串传入，请按所在 Shell 传入 JSON 字符串字面量（bash/zsh/pwsh 7.3+ 下写 `hand call set_gain '"1.2"'`，Windows PowerShell 5.1 / `cmd.exe` 下写 `"\"1.2\""`）。

</details>

<details>
<summary><code>swd:0</code> 是什么？它怎么和 SWD 共用引脚？</summary>
<br />

`swd:0` 是板卡的第 5 路串口（USB 接口 4），接在调试排针的 `SWCLK`（DUT TX）与 `SWDIO`（DUT RX）上。这两根线上电默认为 `swd` 模式；给 DUT 上电后，可在插件脚本中调用 `hand.debug.select("uart")` 将其切换为 `swd:0` 串口（流控仅支持 `"none"`）。

</details>

<details>
<summary>一台宿主机能同时连接几块板卡？</summary>
<br />

`hand device …`、`hand call` 与 `hand download` 可通过 `--device <HW_ID>` 指定目标板卡。通道命令（`hand channel ls|read|send|attach`）要求当前仅有一块在线板卡以便唯一映射 CH344 端口，进行通道操作时请只连接一块板卡。

</details>

</details>

---

## 参与开发

- `host/crates/` — Rust 工作区（`hand`、`hand-daemon`、`hand-control-link`、`hand-contracts`、`hand-test-support`）。
- `firmware/` — RP2354B 板载固件（C、FreeRTOS、TinyUSB、CMSIS-DAP、MicroPython 移植）；子模块位于 `firmware/lib/`。
- `openspec/` — 行为规范（`openspec/specs/`）与控制链路标准字节向量（`openspec/fixtures/`）。
- `doc/` — 架构、硬件与测试文档。

每个克隆激活一次仓库自带的 Git 钩子：

```bash
git config core.hooksPath .githooks
```

验证宿主机工作区（Linux 下运行测试请加 `TMPDIR=/tmp` 前缀以缩短套接字路径）：

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps --document-private-items
```

构建并刷写板载固件：

```bash
git submodule update --init firmware/lib/pico-sdk firmware/lib/FreeRTOS-Kernel \
  firmware/lib/micropython firmware/lib/qcbor firmware/lib/debugprobe
git -C firmware/lib/pico-sdk submodule update --init lib/tinyusb
cmake -S firmware -B build/hand_rp2354b -DPICO_BOARD=hand_rp2354b && cmake --build build/hand_rp2354b -j
cmake -S firmware -B build/pico2 -DPICO_BOARD=pico2 && cmake --build build/pico2 -j
picotool load -f -x build/hand_rp2354b/hand-fw-hand_rp2354b.uf2  # 或 build/pico2/hand-fw-pico2.uf2 — 工件按板卡限定：hand-fw-<board>.uf2
```

---

## 文档导航

- [`doc/design.md`](doc/design.md) — 进程模型、守护进程 IPC、包格式与宿主机架构
- [`doc/hardware.md`](doc/hardware.md) — 板卡拓扑、电源轨、切换开关与完整的 GPIO0–47 分配
- [`doc/testing.md`](doc/testing.md) — 原生 Cargo 验证、进程清理与控制台覆盖
- [`firmware/README.md`](firmware/README.md) — 板载固件构建与刷写指南
- [`firmware/docs/hand-module.md`](firmware/docs/hand-module.md) — 插件脚本使用的 `hand` MicroPython 模块
- [`firmware/docs/file-store.md`](firmware/docs/file-store.md) — Flash 预留数据区与 `fs.*` 存储
- [`openspec/specs/`](openspec/specs/) — 行为契约与线格式规范

---

## 许可协议

HAND 以 [Apache License 2.0](LICENSE) 开源，Copyright (C) 2026 Xiaomi Corporation。第三方与衍生组件见 [NOTICE](NOTICE)。
