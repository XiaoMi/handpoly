# HAND — Hardware Specification

## 1. System Overview

- Single board, phone-sized. One USB-C upstream to PC; all PC-facing functions hang off an on-board USB hub.
- Block diagram (hub port allocation is the backbone of the whole board):

| Hub port (CUB2041, USB 2.0 HS) | Connects to | Purpose | Control |
|---|---|---|---|
| Upstream (Type-C) | PC | Single-cable link, 480 Mbps | HW (topology) |
| USB1 | CH344Q USB-to-4×UART bridge | 4 serial ports visible to PC as native COM ports | HW (always enumerated) |
| USB2 | USB Mux | USB flashing/comm path to DUT | HW topology; mux position `SW` |
| USB3 | On-board MCU (RP2354B) | Control channel (RPC) + DAP-Link SWD | HW topology; DAP-Link function `SW` (firmware) |
| USB4 | Type-A socket | Expansion | HW (always on, no switching) |

## 2. Programmability Overview

| Capability | Programmable? | Via |
|---|---|---|
| Power rails on/off + power-up sequencing | Yes (`HW-default + SW`, default OFF) | MCU control pins SW5V/3V3/1V8/12V/DC1–3 |
| USB Mux position / disconnect | Yes (`HW-default + SW`, default = host PC) | USB_MUX_SEL, OE |
| UART Mux position | Yes (`HW-default + SW`, default = host PC) | UART_MUX1/2_SEL |
| GPIO level/direction, actions, timing | Yes | MCU firmware / plugins |
| ADC sampling | Yes (read) | MCU firmware |
| SWD debug (DAP-Link) | Yes (firmware function) | On-board MCU |
| UART baud/parity per channel | Yes (PC-side, per COM port) | Host application (not MCU) |
| Header voltage domain selection (1.8/3.3/5 V on DUT-side headers) | **No — jumper caps** | Manual wiring; not readable back by software |
| Level-shift direction per UART line | **No — strapped** | SN74LVC1T45 DIR pinned |
| UART Mux group ↔ net mapping (which channels each group spans) | **No — fixed wiring** | PCB |
| 1.8 V GPIO bank (GPIO12–15) | **No — fixed 1.8 V bank** | PCB |
| Protection (fuse/TVS/ESD), inputs, clocks | **No — passive/fixed** | PCB |
| 5 V present LED, per-channel power LEDs, USB-configured LED | **No — hardware-driven** | Wired to rails/chip status |
| MCU status LED | Yes | Firmware |
| USB expansion port (hub port 4) | **No — always active** | Hub wiring |

## 3. Power Subsystem

- Inputs: 5 V via Type-C power input; 12 V via DC jack (DC-044B). Both `HW`.
- Rails generated on board: 3.3 V and 1.8 V from 5 V (JW5027S bucks); 1.1 V feeds the MCU core rail only (not exported).

| Output | Source | Rated | Control |
|---|---|---|---|
| 5V_OUT | 5 V input rail | ≤ 2 A (shared input budget) | `HW-default + SW` (default OFF) |
| 3V3_OUT | Buck | 1.2 A | `HW-default + SW` (default OFF) |
| 1V8_OUT | Buck | 1.2 A | `HW-default + SW` (default OFF) |
| 12V_OUT | 12 V input rail | ~0.5 A | `HW-default + SW` (default OFF) |
| DC1–DC3_OUT | External direct inputs | ≤ 12 V, set by external supply | `HW-default + SW` (default OFF) |
| Controlled Type-C power out | 5 V, shares input budget | — | `SW` (same switch as 5V_OUT) |

- Power-up sequencing across rails: `SW` (firmware feature).
- Protection: polyfuse per output (LB-mSMD300), TVS/ESD on every external line — `HW`. 5 V power LED — `HW`.

## 4. UART Subsystem (4 channels)

- Bridge: CH344Q — the 4 UARTs appear to the PC as 4 native COM ports; vendor flashing tools and log readers talk to them directly. Ports are always enumerated; no firmware enable/disable.
- Per channel: level shifting (product-side 1.8 V / 5 V ↔ 3.3 V board side, SN74LVC1T45), 33 Ω series, ESD — `HW`.
- Channel independence: any channel's state does not affect the others — `HW`.

| Item | Control |
|---|---|
| Baud / line params per channel | `SW` (set by PC application on its COM port) |
| UART Mux group position (see states below) | `HW-default + SW` (strap default = host; MCU switches via UART_MUXx_SEL) |
| Which UART channels each mux group spans | `HW` (fixed wiring) |

- Mux group wiring: group 1 = UART0 ↔ MCU1 / MCU2 (`MCU1_Burn` / `MCU2_COM` nets); group 2 = UART1 ↔ MCU3 / MCU4. UART2/3 are direct (no mux).
- Each group is an SPDT per UART line (TX and RX switched together); pole = product main MCU, throws = host (CH344Q) and product-internal MCU. SEL is active-high conduct:

| SEL1 | SEL2 | State | Use |
|---|---|---|---|
| 1 | 0 | Host connected (**power-on default**, strap) | Flashing / host-side log |
| 0 | 1 | Product-internal link | Product normal operation (auto-switched back after flash) |
| 0 | 0 | Fully disconnected | Debug isolation |
| 1 | 1 | Forbidden | Shorts host port to the product-internal MCU |

- Muxed DUT-side signals exposed on double-row headers, e.g. MCU1_Burn / MCU2_COM nets — `HW`.

## 5. USB Debug Path (USB Mux)

- 1× Type-A socket to DUT, USB 2.0 HS, straight-through to PC (hub port 2) — data does not pass the MCU. Topology `HW`.
- 2:1 mux with dedicated switch:

| Behavior | Control |
|---|---|
| DUT USB ↔ host PC (flash/comm) | `SW` |
| DUT USB ↔ product-internal counterpart | `SW` |
| Full disconnect (OE high) — simulates unplug | `SW` |
| Default position | `HW` (strap, default = host PC) |

## 6. Control MCU (RP2354B)

- Firmware platform (MicroPython base firmware + plugins); runs timing-critical actions on-board.
- Exported IO on 2.54 mm double-row headers (one GND row per header) — all `SW` unless noted:

| Resource | Capability | Control |
|---|---|---|
| GPIO28–39 (12), 3.3 V | General-purpose IO: push-pull out / in / hi-Z | `SW` |
| GPIO12–15 (4) | 1.8 V bank (MOSFET-shifted; bank voltage fixed) | Direction/value `SW`; voltage `HW` |
| GPIO40–47 (8) | ADC sampling; dual-use as digital IO | `SW` |
| GPIO16–19 | SWD to product: SWCLK/SWDIO/SWO/nRESET (DAP-Link, fixed function) | `SW` (firmware); wiring `HW` |
| GPIO0–11, 20–27 | Board-internal: power/mux controls (12), UART activity LEDs (8) | Not exported |
| PWM, I2C, SPI, PIO | Available to plugins on the exported pins above | `SW` |

- General-purpose external IO total: **24** (12 × 3.3 V + 4 × 1.8 V + 8 dual-use ADC); 28 DUT-facing signal pins including the 4 SWD lines.

- MCU control nets: SW5V/SW3V3/SW1V8/SW12V/SWDC1–3, USB_MUX_SEL, UART_MUX1/2_SEL1/2 — `SW`.
- Indicators: 8 UART activity LEDs on GPIO20–27 (`SW`, decorative); MCU status LED `SW`; per-channel power / USB-configured LEDs `HW`.

## 7. Safety Defaults (boot state, `HW`)

- All power switches default OFF (MCU control pins pulled down).
- USB/UART muxes default to "connect PC" via hard pull-up/pull-down straps.
- Board boots into a safe, deterministic state regardless of firmware state — safe for hot-connecting a DUT.

## 8. Connector Summary

| Connector | Type | Function |
|---|---|---|
| PC upstream | USB-C (data) | PC single-cable link |
| DUT USB | USB-A ×1 | USB flash/comm path (muxed) |
| Controlled power out | USB-C ×1 | 5 V switched DUT supply |
| Power in | Type-C ×1 (5 V), DC jack ×1 (12 V) | Board supply |
| UART/Mux to DUT | 2.54 mm double-row headers ×4 groups | 4 UART + 2 mux groups |
| GPIO/ADC to DUT | 2.54 mm headers (double-row, GND row) | 24 general-purpose GPIO + 8 ADC dual-use + 4 SWD |
| Power out | 3-pin headers ×7 | 4 switched rails + DC1–3 pass-through |
| Expansion | USB-A ×1 (hub port 4) | Reserved |

## 9. Pin Map

### 9.1 Complete GPIO assignment (RP2354B, GPIO0–47)

RP2354B exposes 48 user GPIOs (GPIO0–47; GPIO40–47 are ADC-capable). All 48 are allocated on this board — none left free. (QSPI pins are unused: the chip boots from internal flash; crystal/SWD/RUN/USB pins are function pins, not user GPIO.)

All 48 GPIOs, one by one. On every DUT-facing header the odd pins carry signals, the even pins are GND.

| GPIO | Signal / Net | Routed to | Function |
|---|---|---|---|
| 0 | SW1V8 † | internal | 1.8 V rail switch enable |
| 1 | SW3V3 † | internal | 3.3 V rail switch enable |
| 2 | SW5V † | internal | 5 V rail switch enable |
| 3 | SW12V † | internal | 12 V rail switch enable |
| 4 | SWDC1 | internal | Pass-through DC1 switch enable |
| 5 | SWDC2 | internal | Pass-through DC2 switch enable |
| 6 | SWDC3 | internal | Pass-through DC3 switch enable |
| 7 | USB_MUX_SEL | internal | USB Mux select |
| 8 | UART_MUX1_SEL1 | internal | UART Mux group 1 — host position |
| 9 | UART_MUX1_SEL2 | internal | UART Mux group 1 — product-internal position |
| 10 | UART_MUX2_SEL1 | internal | UART Mux group 2 — host position |
| 11 | UART_MUX2_SEL2 | internal | UART Mux group 2 — product-internal position |
| 12 | GPIO12_1V8 | J17 pin 1 | General IO, 1.8 V bank |
| 13 | GPIO13_1V8 | J17 pin 3 | General IO, 1.8 V bank |
| 14 | GPIO14_1V8 | J17 pin 5 | General IO, 1.8 V bank |
| 15 | GPIO15_1V8 | J17 pin 7 | General IO, 1.8 V bank |
| 16 | SWCLK_OUT | J19 pin 1 (100 Ω) | SWD clock to product |
| 17 | SWDIO_OUT | J19 pin 3 (100 Ω) | SWD data to product |
| 18 | SWO_OUT | J19 pin 5 (100 Ω) | Trace output |
| 19 | nRESET_OUT | J19 pin 7 (100 Ω) | Target reset |
| 20 | UART0_TX_LED | internal LED | UART0 TX activity |
| 21 | UART0_RX_LED | internal LED | UART0 RX activity |
| 22 | UART1_TX_LED | internal LED | UART1 TX activity |
| 23 | UART1_RX_LED | internal LED | UART1 RX activity |
| 24 | UART2_TX_LED | internal LED | UART2 TX activity |
| 25 | UART2_RX_LED | internal LED | UART2 RX activity |
| 26 | UART3_TX_LED | internal LED | UART3 TX activity |
| 27 | UART3_RX_LED | internal LED | UART3 RX activity |
| 28 | GPIO28 | J15 pin 1 (1 kΩ + ESD) | General IO, 3.3 V |
| 29 | GPIO29 | J15 pin 3 (1 kΩ + ESD) | General IO, 3.3 V |
| 30 | GPIO30 | J15 pin 5 (1 kΩ + ESD) | General IO, 3.3 V |
| 31 | GPIO31 | J15 pin 7 (1 kΩ + ESD) | General IO, 3.3 V |
| 32 | GPIO32 | J15 pin 9 (1 kΩ + ESD) | General IO, 3.3 V |
| 33 | GPIO33 | J15 pin 11 (1 kΩ + ESD) | General IO, 3.3 V |
| 34 | GPIO34 | J16 pin 1 (1 kΩ + ESD) | General IO, 3.3 V |
| 35 | GPIO35 | J16 pin 3 (1 kΩ + ESD) | General IO, 3.3 V |
| 36 | GPIO36 | J16 pin 5 (1 kΩ + ESD) | General IO, 3.3 V |
| 37 | GPIO37 | J16 pin 7 (1 kΩ + ESD) | General IO, 3.3 V |
| 38 | GPIO38 | J16 pin 9 (1 kΩ + ESD) | General IO, 3.3 V |
| 39 | GPIO39 | J16 pin 11 (1 kΩ + ESD) | General IO, 3.3 V |
| 40 | ADC0 | J20 pin 1 (1 kΩ) | ADC / digital dual-use |
| 41 | ADC1 | J20 pin 3 (1 kΩ) | ADC / digital dual-use |
| 42 | ADC2 | J20 pin 5 (1 kΩ) | ADC / digital dual-use |
| 43 | ADC3 | J20 pin 7 (1 kΩ) | ADC / digital dual-use |
| 44 | ADC4 | J20 pin 9 (1 kΩ) | ADC / digital dual-use |
| 45 | ADC5 | J20 pin 11 (1 kΩ) | ADC / digital dual-use |
| 46 | ADC6 | J20 pin 13 (1 kΩ) | ADC / digital dual-use |
| 47 | ADC7 | J20 pin 15 (1 kΩ) | ADC / digital dual-use |

- LED mapping rule: GPIO pairs drive each UART — (GPIO20, 21) = UART0 (TX, RX), (22, 23) = UART1, (24, 25) = UART2, (26, 27) = UART3. Even GPIO = TX LED, odd = RX LED. Verified by wire tracing (not assumed: the UART2_TX wire visibly skips pin 24/IOVDD3 and lands on pin 25).
- † GPIO0–3 carry the four rail-switch enables; GPIO0 = SW1V8 is confirmed, GPIO1–3 follow ascending rail voltage — final order per netlist export.

### 9.2 Other external interfaces

| Interface | Format | Signals |
|---|---|---|
| UART ×4 | Double-row headers | CH344Q UART0–3 → level shift (1.8/3.3/5 V, jumper-selected) → MCU1–4_TX/RX; mux group 1 exposes MCU1_Burn (flash path) / MCU2_COM (product-internal path) |
| DUT USB | USB-A ×1 | HSD1± (host side) / HSD2± (product-internal side) via USB Mux |
| Power out | 1×3 ×7 | VCC_5V_OUT, VCC_3V3_OUT, VCC_1V8_OUT, VCC_12V_OUT, VCC_DC1–3_OUT (each fused + TVS) |

## 10. Firmware Channel Baseline (`hand_rp2354b`)

Firmware board profile `hand_rp2354b` reports `hand_rp2354b` (`HAND_BOARD_ID`,
matching `hand.board` in the MicroPython REPL) and answers `board.describe` on
the control link with the six channel declarations its one channel table holds,
in locator order:

| Locator | Transport | Endpoint | USB identity | Interface | Source |
|---|---|---|---|---|---|
| `repl:0` | `uart` | `control`, stream `0` | — | — | VM stdin/stdout rings (`HAND_STREAM_KIND_REPL`) |
| `serial:0` | `uart` | `usb`, `attached` | `1a86:55d5` (`6790:21973`) | `0` | CH344Q UART0 |
| `serial:1` | `uart` | `usb`, `attached` | `1a86:55d5` (`6790:21973`) | `2` | CH344Q UART1 |
| `serial:2` | `uart` | `usb`, `attached` | `1a86:55d5` (`6790:21973`) | `4` | CH344Q UART2 |
| `serial:3` | `uart` | `usb`, `attached` | `1a86:55d5` (`6790:21973`) | `6` | CH344Q UART3 |
| `swd:0` | `uart` | `usb`, `board` | board's own (`2e8a:0009`) | `4` | RP2354B DUT UART CDC (`HAND_USB_ITF_UART`) |

The composite enumerates six USB functions: control CDC 0/1
(`HAND_USB_ITF_CDC_CTL`), reset 2 (`HAND_USB_ITF_RESET`), DAP-Link 3
(`HAND_USB_ITF_DAP`), and the DUT UART CDC 4/5 (`HAND_USB_ITF_UART`); the REPL
is no USB function of its own, and its bytes ride the control link's stream 0.
This six-interface baseline is unchanged.

### `pico2` baseline

`pico2` (`HAND_BOARD_ID` `"pico2"`) reports three static channels in locator
order:

| Locator | Transport | Endpoint | USB identity | Interface | Source |
|---|---|---|---|---|---|
| `repl:0` | `uart` | `control`, stream `0` | — | — | VM stdin/stdout rings (`HAND_STREAM_KIND_REPL`) |
| `serial:0` | `uart` | `usb`, `board` | board's own (`2e8a:0009`) | `6` (`HAND_USB_ITF_SERIAL`) | RP2350 UART1, TX GPIO4, RX GPIO5 |
| `swd:0` | `uart` | `usb`, `board` | board's own (`2e8a:0009`) | `4` (`HAND_USB_ITF_UART`) | RP2350 UART0 on GPIO16/17, DUT UART CDC |

The `pico2` composite enumerates eight USB interfaces numbered 0 through 7:
control CDC 0/1 (`control`), reset 2 (`Reset`), CMSIS-DAP 3 (`CMSIS-DAP`), DUT
UART CDC 4/5 (`UART`), and the board serial CDC on interfaces 6/7 whose
interface 6 string is `serial:0`. There is no REPL CDC.

`serial:0` is bridged to UART1 on TX GPIO4 and RX GPIO5 (`GPIO_FUNC_UART`, not
UART auxiliary) and is independent of the `swd`/`uart` debug function: it
serves bytes in both functions without touching the debug lines. It starts at
115200 8N1, follows the host's line coding on its own CDC instance (5–8 data
bits, 1 or 2 stop bits, no/odd/even parity, no bit-rate ceiling), and runs with
no flow control on a best-effort bounded pump. GPIO4 and GPIO5 are reserved
board pins. Because static `swd:0` uses UART0 and static `serial:0` uses UART1,
`pico2` refuses package `board`-device UART carriers with `no uart instance is
free: both are in use`; `hand_rp2354b` keeps its six-interface baseline and its
one free board UART instance.
