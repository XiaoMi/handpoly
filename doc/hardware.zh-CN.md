# HAND — 硬件规格

## 1. 系统概览

- 单板，手机大小。一根 USB-C 上游线接 PC，所有面向 PC 的功能都挂在一颗板载 USB Hub 上。
- 框图（Hub 端口怎么分配，是整块板子的骨架）：

| Hub 端口（CUB2041，USB 2.0 HS） | 接到 | 用途 | 控制 |
|---|---|---|---|
| 上游（Type-C） | PC | 单线连接，480 Mbps | HW（拓扑） |
| USB1 | CH344Q USB 转 4×UART 桥 | PC 上看到的 4 个原生 COM 口 | HW（始终枚举） |
| USB2 | USB 切换开关 | 到 DUT 的 USB 烧录/通信通路 | HW 拓扑；开关位置 `SW` |
| USB3 | 板载 MCU（RP2354B） | 控制通道（RPC）+ DAP-Link SWD | HW 拓扑；DAP-Link 功能 `SW`（固件） |
| USB4 | Type-A 母座 | 扩展 | HW（常通，不可切换） |

## 2. 可编程能力一览

| 能力 | 可编程？ | 靠什么 |
|---|---|---|
| 电源轨开关 + 上电时序 | 是（`HW 默认 + SW`，默认关） | MCU 控制引脚 SW5V/3V3/1V8/12V/DC1–3 |
| USB 切换开关位置 / 断开 | 是（`HW 默认 + SW`，默认接 host PC） | USB_MUX_SEL、OE |
| UART 切换开关位置 | 是（`HW 默认 + SW`，默认接 host PC） | UART_MUX1/2_SEL |
| GPIO 电平/方向、动作、时序 | 是 | MCU 固件 / 插件 |
| ADC 采样 | 是（只读） | MCU 固件 |
| SWD 调试（DAP-Link） | 是（固件功能） | 板载 MCU |
| 每个通道的 UART 波特率/校验 | 是（PC 侧，按 COM 口） | 宿主机应用（不归 MCU） |
| 排针电平域选择（DUT 侧排针 1.8/3.3/5 V） | **否——跳线帽** | 手动接线；软件读不回来 |
| 每根 UART 线的电平转换方向 | **否——硬件固定** | SN74LVC1T45 的 DIR 引脚固定 |
| UART 切换组 ↔ 网络的对应关系（每组覆盖哪些通道） | **否——固定走线** | PCB |
| 1.8 V GPIO 组（GPIO12–15） | **否——固定 1.8 V** | PCB |
| 保护（保险丝/TVS/ESD）、输入、时钟 | **否——无源/固定** | PCB |
| 5 V 电源指示灯、每通道电源指示灯、USB 已配置指示灯 | **否——硬件驱动** | 接在电源轨/芯片状态上 |
| MCU 状态灯 | 是 | 固件 |
| USB 扩展口（Hub 端口 4） | **否——常通** | Hub 走线 |

## 3. 电源子系统

- 输入：Type-C 电源口进 5 V；DC 插座（DC-044B）进 12 V。两者都是 `HW`。
- 板上生成的电源轨：5 V 经 JW5027S 降压得到 3.3 V 和 1.8 V；1.1 V 只给 MCU 内核供电，不导出。

| 输出 | 来源 | 额定 | 控制 |
|---|---|---|---|
| 5V_OUT | 5 V 输入轨 | ≤ 2 A（与输入共用预算） | `HW 默认 + SW`（默认关） |
| 3V3_OUT | 降压 | 1.2 A | `HW 默认 + SW`（默认关） |
| 1V8_OUT | 降压 | 1.2 A | `HW 默认 + SW`（默认关） |
| 12V_OUT | 12 V 输入轨 | ~0.5 A | `HW 默认 + SW`（默认关） |
| DC1–DC3_OUT | 外部直接输入 | ≤ 12 V，由外部电源决定 | `HW 默认 + SW`（默认关） |
| 受控 Type-C 电源输出 | 5 V，与输入共用预算 | — | `SW`（与 5V_OUT 同一个开关） |

- 各电源轨之间的上电时序：`SW`（固件功能）。
- 保护：每路输出都有自恢复保险丝（LB-mSMD300），每根对外线都有 TVS/ESD——`HW`。5 V 电源指示灯——`HW`。

## 4. UART 子系统（4 通道）

- 桥芯片：CH344Q——4 路 UART 在 PC 上就是 4 个原生 COM 口，厂商烧录工具和日志读取工具可以直接用。端口始终枚举，固件不能开关。
- 每通道：电平转换（产品侧 1.8 V / 5 V ↔ 板侧 3.3 V，SN74LVC1T45）、33 Ω 串联电阻、ESD——`HW`。
- 通道互相独立：任一通道的状态不影响其他通道——`HW`。

| 项目 | 控制 |
|---|---|
| 每通道波特率/线路参数 | `SW`（PC 应用在自己的 COM 口上设置） |
| UART 切换组位置（状态见下表） | `HW 默认 + SW`（硬件默认接 host；MCU 通过 UART_MUXx_SEL 切换） |
| 每个切换组覆盖哪些 UART 通道 | `HW`（固定走线） |

- 切换组走线：组 1 = UART0 ↔ MCU1 / MCU2（网络 `MCU1_Burn` / `MCU2_COM`）；组 2 = UART1 ↔ MCU3 / MCU4。UART2/3 直连，没有切换开关。
- 每组在每根 UART 线上都是一个 SPDT（TX 和 RX 一起切）；公共端接产品主 MCU，两路分别接 host（CH344Q）和产品内部 MCU。SEL 高电平导通：

| SEL1 | SEL2 | 状态 | 用途 |
|---|---|---|---|
| 1 | 0 | 接 host（**上电默认**，硬件决定） | 烧录 / host 侧看日志 |
| 0 | 1 | 接产品内部 | 产品正常运行（烧录完自动切回来） |
| 0 | 0 | 完全断开 | 调试隔离 |
| 1 | 1 | 禁止 | 会把 host 口短接到产品内部 MCU |

- 切换后的 DUT 侧信号引到双排排针上，例如 MCU1_Burn / MCU2_COM 这两组网络——`HW`。

## 5. USB 调试通路（USB 切换开关）

- 1 个 Type-A 母座接 DUT，USB 2.0 HS，直通 PC（Hub 端口 2）——数据不经过 MCU。拓扑 `HW`。
- 2:1 切换开关，专用控制：

| 行为 | 控制 |
|---|---|
| DUT USB ↔ host PC（烧录/通信） | `SW` |
| DUT USB ↔ 产品内部对端 | `SW` |
| 完全断开（OE 拉高）——相当于拔线 | `SW` |
| 默认位置 | `HW`（硬件决定，默认接 host PC） |

## 6. 控制 MCU（RP2354B）

- 固件平台（MicroPython 基础固件 + 插件）；对时序敏感的动作在板上执行。
- 导出 IO 在 2.54 mm 双排排针上（每个排针带一排 GND）——除注明外全部 `SW`：

| 资源 | 能力 | 控制 |
|---|---|---|
| GPIO28–39（12），3.3 V | 通用 IO：推挽输出 / 输入 / 高阻 | `SW` |
| GPIO12–15（4） | 1.8 V 组（MOSFET 电平转换；组电压固定） | 方向/电平 `SW`；电压 `HW` |
| GPIO40–47（8） | ADC 采样；也可当数字 IO | `SW` |
| GPIO16–19 | 到产品的 SWD：SWCLK/SWDIO/SWO/nRESET（DAP-Link，功能固定） | `SW`（固件）；走线 `HW` |
| GPIO0–11、20–27 | 板内使用：电源/切换控制（12）、UART 活动指示灯（8） | 不导出 |
| PWM、I2C、SPI、PIO | 插件可在上面的导出引脚上使用 | `SW` |

- 通用对外 IO 合计 **24** 个（12 × 3.3 V + 4 × 1.8 V + 8 个 ADC 复用）；面向 DUT 的信号引脚 28 个，含 4 根 SWD 线。

- MCU 控制网络：SW5V/SW3V3/SW1V8/SW12V/SWDC1–3、USB_MUX_SEL、UART_MUX1/2_SEL1/2——`SW`。
- 指示灯：GPIO20–27 上的 8 个 UART 活动灯（`SW`，装饰用）；MCU 状态灯 `SW`；每通道电源指示灯 / USB 已配置指示灯 `HW`。

## 7. 安全默认值（上电状态，`HW`）

- 所有电源开关默认断开（MCU 控制引脚下拉）。
- USB/UART 切换开关通过硬件上下拉默认接到"接 PC"。
- 不管固件处于什么状态，板子上电都进入同一个安全、确定的状态——可以放心热插 DUT。

## 8. 连接器一览

| 连接器 | 类型 | 功能 |
|---|---|---|
| PC 上游 | USB-C（数据） | PC 单线连接 |
| DUT USB | USB-A ×1 | USB 烧录/通信通路（经切换开关） |
| 受控电源输出 | USB-C ×1 | 5 V 受控 DUT 供电 |
| 电源输入 | Type-C ×1（5 V）、DC 插座 ×1（12 V） | 板子供电 |
| 到 DUT 的 UART/切换 | 2.54 mm 双排排针 ×4 组 | 4 路 UART + 2 个切换组 |
| 到 DUT 的 GPIO/ADC | 2.54 mm 排针（双排，带 GND 排） | 24 个通用 GPIO + 8 个 ADC 复用 + 4 根 SWD |
| 电源输出 | 3 脚排针 ×7 | 4 路受控电源轨 + DC1–3 直通 |
| 扩展 | USB-A ×1（Hub 端口 4） | 预留 |

## 9. 引脚表

### 9.1 完整 GPIO 分配（RP2354B，GPIO0–47）

RP2354B 有 48 个用户 GPIO（GPIO0–47；GPIO40–47 带 ADC）。这块板把 48 个全部分配掉了，没有空闲。（QSPI 引脚没用：芯片从内部 Flash 启动；晶振/SWD/RUN/USB 引脚是功能引脚，不算用户 GPIO。）

48 个 GPIO 逐个列出。所有面向 DUT 的排针上，奇数脚是信号，偶数脚是 GND。

| GPIO | 信号 / 网络 | 走到 | 功能 |
|---|---|---|---|
| 0 | SW1V8 † | 板内 | 1.8 V 电源轨开关使能 |
| 1 | SW3V3 † | 板内 | 3.3 V 电源轨开关使能 |
| 2 | SW5V † | 板内 | 5 V 电源轨开关使能 |
| 3 | SW12V † | 板内 | 12 V 电源轨开关使能 |
| 4 | SWDC1 | 板内 | DC1 直通开关使能 |
| 5 | SWDC2 | 板内 | DC2 直通开关使能 |
| 6 | SWDC3 | 板内 | DC3 直通开关使能 |
| 7 | USB_MUX_SEL | 板内 | USB 切换开关选择 |
| 8 | UART_MUX1_SEL1 | 板内 | UART 切换组 1 —— host 位置 |
| 9 | UART_MUX1_SEL2 | 板内 | UART 切换组 1 —— 产品内部位置 |
| 10 | UART_MUX2_SEL1 | 板内 | UART 切换组 2 —— host 位置 |
| 11 | UART_MUX2_SEL2 | 板内 | UART 切换组 2 —— 产品内部位置 |
| 12 | GPIO12_1V8 | J17 第 1 脚 | 通用 IO，1.8 V 组 |
| 13 | GPIO13_1V8 | J17 第 3 脚 | 通用 IO，1.8 V 组 |
| 14 | GPIO14_1V8 | J17 第 5 脚 | 通用 IO，1.8 V 组 |
| 15 | GPIO15_1V8 | J17 第 7 脚 | 通用 IO，1.8 V 组 |
| 16 | SWCLK_OUT | J19 第 1 脚（100 Ω） | 到产品的 SWD 时钟 |
| 17 | SWDIO_OUT | J19 第 3 脚（100 Ω） | 到产品的 SWD 数据 |
| 18 | SWO_OUT | J19 第 5 脚（100 Ω） | 跟踪输出 |
| 19 | nRESET_OUT | J19 第 7 脚（100 Ω） | 目标复位 |
| 20 | UART0_TX_LED | 板内 LED | UART0 TX 活动 |
| 21 | UART0_RX_LED | 板内 LED | UART0 RX 活动 |
| 22 | UART1_TX_LED | 板内 LED | UART1 TX 活动 |
| 23 | UART1_RX_LED | 板内 LED | UART1 RX 活动 |
| 24 | UART2_TX_LED | 板内 LED | UART2 TX 活动 |
| 25 | UART2_RX_LED | 板内 LED | UART2 RX 活动 |
| 26 | UART3_TX_LED | 板内 LED | UART3 TX 活动 |
| 27 | UART3_RX_LED | 板内 LED | UART3 RX 活动 |
| 28 | GPIO28 | J15 第 1 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 29 | GPIO29 | J15 第 3 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 30 | GPIO30 | J15 第 5 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 31 | GPIO31 | J15 第 7 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 32 | GPIO32 | J15 第 9 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 33 | GPIO33 | J15 第 11 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 34 | GPIO34 | J16 第 1 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 35 | GPIO35 | J16 第 3 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 36 | GPIO36 | J16 第 5 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 37 | GPIO37 | J16 第 7 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 38 | GPIO38 | J16 第 9 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 39 | GPIO39 | J16 第 11 脚（1 kΩ + ESD） | 通用 IO，3.3 V |
| 40 | ADC0 | J20 第 1 脚（1 kΩ） | ADC / 数字复用 |
| 41 | ADC1 | J20 第 3 脚（1 kΩ） | ADC / 数字复用 |
| 42 | ADC2 | J20 第 5 脚（1 kΩ） | ADC / 数字复用 |
| 43 | ADC3 | J20 第 7 脚（1 kΩ） | ADC / 数字复用 |
| 44 | ADC4 | J20 第 9 脚（1 kΩ） | ADC / 数字复用 |
| 45 | ADC5 | J20 第 11 脚（1 kΩ） | ADC / 数字复用 |
| 46 | ADC6 | J20 第 13 脚（1 kΩ） | ADC / 数字复用 |
| 47 | ADC7 | J20 第 15 脚（1 kΩ） | ADC / 数字复用 |

- LED 对应规则：每路 UART 用一对 GPIO——（GPIO20, 21）= UART0（TX, RX），（22, 23）= UART1，（24, 25）= UART2，（26, 27）= UART3。偶数 GPIO = TX 灯，奇数 = RX 灯。这是按走线核对出来的，不是猜的：UART2_TX 那根线明显绕开了 24 脚/IOVDD3，落在 25 脚上。
- † GPIO0–3 是四路电源轨开关的使能；GPIO0 = SW1V8 已确认，GPIO1–3 按电源轨电压升序排——最终顺序以网表导出为准。

### 9.2 其他对外接口

| 接口 | 形式 | 信号 |
|---|---|---|
| UART ×4 | 双排排针 | CH344Q UART0–3 → 电平转换（1.8/3.3/5 V，跳线选择）→ MCU1–4_TX/RX；切换组 1 引出 MCU1_Burn（烧录通路）/ MCU2_COM（产品内部通路） |
| DUT USB | USB-A ×1 | HSD1±（host 侧）/ HSD2±（产品内部侧），经 USB 切换开关 |
| 电源输出 | 1×3 ×7 | VCC_5V_OUT、VCC_3V3_OUT、VCC_1V8_OUT、VCC_12V_OUT、VCC_DC1–3_OUT（每路都带保险丝 + TVS） |

## 10. 固件通道基线（`hand_rp2354b`）

固件板级 profile `hand_rp2354b` 上报 `hand_rp2354b`（即 `HAND_BOARD_ID`，与 MicroPython REPL 里的 `hand.board` 一致），并在控制链路上用 `board.describe` 回答通道表里的六条通道声明，顺序就是 locator 顺序：

| Locator | 传输 | 端点 | USB 身份 | 接口 | 来源 |
|---|---|---|---|---|---|
| `repl:0` | `uart` | `control`，流 `0` | — | — | VM 的 stdin/stdout 环形缓冲区（`HAND_STREAM_KIND_REPL`） |
| `serial:0` | `uart` | `usb`，`attached` | `1a86:55d5`（`6790:21973`） | `0` | CH344Q UART0 |
| `serial:1` | `uart` | `usb`，`attached` | `1a86:55d5`（`6790:21973`） | `2` | CH344Q UART1 |
| `serial:2` | `uart` | `usb`，`attached` | `1a86:55d5`（`6790:21973`） | `4` | CH344Q UART2 |
| `serial:3` | `uart` | `usb`，`attached` | `1a86:55d5`（`6790:21973`） | `6` | CH344Q UART3 |
| `swd:0` | `uart` | `usb`，`board` | 板卡自身（`2e8a:0009`） | `4` | RP2354B 的 DUT UART CDC（`HAND_USB_ITF_UART`） |

复合设备枚举出六个 USB 功能：控制 CDC 0/1（`HAND_USB_ITF_CDC_CTL`）、复位 2（`HAND_USB_ITF_RESET`）、DAP-Link 3（`HAND_USB_ITF_DAP`）、DUT UART CDC 4/5（`HAND_USB_ITF_UART`）；REPL 本身不是一个 USB 功能，它的字节走控制链路的流 0。
