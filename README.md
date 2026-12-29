<div align="center">

# HANDPoly

**Hardware Automation aNd Debugger** — give AI coding agents and CI jobs physical hands on real hardware.

[**Get Started**](#get-started) &nbsp;&bull;&nbsp; [**Why HAND**](#why-hand) &nbsp;&bull;&nbsp; [**Features**](#features) &nbsp;&bull;&nbsp; [**Hardware**](#hardware-at-a-glance) &nbsp;&bull;&nbsp; [**FAQ**](#faq) &nbsp;&bull;&nbsp; [**Documentation**](#documentation)

**Language:** [**English**](README.md) &nbsp;|&nbsp; [**简体中文**](README.zh-CN.md)

![Host platforms](https://img.shields.io/badge/host-Linux%20%7C%20Windows%20%7C%20macOS-0a7ea4?style=flat)
![Board MCU](https://img.shields.io/badge/board-RP2354B%20%2B%20MicroPython-2ea44f?style=flat)
![Contracts](https://img.shields.io/badge/contracts-OpenSpec-6f42c1?style=flat)

**HANDPoly (Hardware Automation aNd Debugger) is abbreviated as HAND below and in the code repositories (CLI command: `hand`).**

</div>

---

## Why HAND

A coding agent can already write firmware, compile it and fix its own errors. **That loop stops the moment the code meets a physical board:**

- **A replug renames every serial port.** Move a hub or an adapter and `COM5` becomes `COM12`, `/dev/ttyUSB0` becomes `/dev/ttyUSB2`, breaking scripts and flash commands.
- **One owner per port.** Keep a serial monitor open and your flasher or agent fails with `Port busy`; close the monitor to flash and you miss the first 200 ms of boot logs after reset.
- **Device settings are trapped on one laptop.** Which port is the boot UART, at what baud rate, which pin controls reset or `BOOT0` — move the board to a colleague's desk or a CI runner and you configure it all over again.
- **Jumper and power actions still need a human hand.** Flipping a boot strap, cycling power on a wedged target, or switching a USB/UART path halts an otherwise autonomous run.

**HAND closes that loop.** It pairs a phone-sized controller board over one USB-C cable with a resident host daemon and an agent-native CLI (`hand`):

- **Share serial ports with your agent — like `tmux` for hardware.** Stay attached in a live raw terminal while your agent reads history or sends commands on the same channel, and let external flashers borrow the port without dropping your session.
- **Never chase shifting `COM` or `ttyUSB` numbers again.** Every board has a fixed 16-hex-digit `hw_id` and fixed channel names (`serial:0`–`serial:3`, `swd:0`) with product aliases, so replugging cables never changes your commands.
- **The configuration travels on the board.** Publish your product manifest and MicroPython script once to the board's flash (`/product/plugin.pkg`) — plug it into any Linux, Windows or macOS machine and it works out of the box.
- **One USB-C cable replaces a desk of dongles and jumpers.** Switched power rails, multi-channel UARTs, USB/UART muxes, CMSIS-DAP SWD debug and exported GPIOs are all driven from on-board MicroPython.
- **Built for AI agents from day one.** One `hand --skill` command gives any agent the complete manual offline, and every command speaks clean `stdout` payloads and structured `--json`.

---

## Get started

1. **Install `hand`** from source (Linux, Windows 10 1809+, or macOS):

   ```bash
   cargo install --path host/crates/hand --locked
   ```

   Driving HAND from an agent? Print the built-in manual offline:

   ```bash
   hand --skill
   ```

2. **Connect the board over one USB-C cable and discover it.** The background daemon starts automatically on demand:

   ```bash
   hand device list
   hand device status --json
   ```

3. **Publish your product plugin to the board.** Validate `.hand/plugin.json` and its MicroPython script offline, then write the package to the board's flash (stop the running product first):

   ```bash
   hand plugin check .hand/plugin.json
   hand device setup --device 05B8FFD649769855
   ```

   When only one board is connected, `--device` can be omitted on the commands below.

4. **Power the target, flash it and watch the console:**

   ```bash
   # Call a Python function defined in your board's plugin script
   hand call power_on

   # Run a declared download target (pre_download -> programmer -> post_download)
   hand download build/firmware.elf --target swd

   # Read recent serial output without disturbing any open terminal
   hand channel read serial:0 --tail 8k

   # Or attach in raw terminal mode (Ctrl-A Ctrl-C detaches)
   hand channel attach serial:0 --tail 2k --record boot.log
   ```

---

## Features

<table>
<tr>
<td width="50%" valign="middle">

### `tmux`-like channel multiplexing

The resident daemon owns the serial ports and records every channel into a ring buffer — even when no terminal is open. Capture is best-effort: the ring is bounded and data may be lost, and a successful `--record` file does not imply complete data.

Stay attached in raw mode (`Ctrl-A Ctrl-C` to detach) while your agent non-destructively reads retained logs (`hand channel read`) or sends commands (`hand channel send`) on the same port.

[Channel contract →](openspec/specs/channel-management/spec.md)

</td>
<td width="50%">

```bash
# Terminal 1: attached in raw mode, recording received bytes
$ hand channel attach serial:0 --tail 1k --record run.bin
[00:00.012] Booting lock-fw v2.4.0...
[00:00.045] Ready. Type 'help' for commands.

# Terminal 2: an agent writes and reads without evicting terminal 1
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

### Seamless port leasing for flashers

External programmers (`esptool`, `stm32flash`, `probe-rs`) need exclusive access to the serial port or debug probe.

`hand download` lends the board and channel, settles the image, runs `pre_download`, runs the programmer, runs `post_download` and releases the lease on every exit path. Any open `hand channel attach` session pauses in place and automatically resumes streaming the moment capture returns.

[Download contract →](openspec/specs/product-plugin/spec.md)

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

# In the terminal that stayed attached, on stderr:
2026-11-09T08:12:31Z serial:0 lent to download; waiting for the lease to end (Ctrl-A Ctrl-C detaches)
2026-11-09T08:12:47Z serial:0 lease ended; waiting for capture to resume automatically
2026-11-09T08:12:49Z serial:0 capture resumed
```

</td>
</tr>
<tr>
<td width="50%" valign="middle">

### On-board product packages

`hand device setup` builds `plugin.json` and its script into a canonical `HPKG` package, writes it to `/product/plugin.pkg` in the board's flash and verifies the read-back. A successful setup confirms that the package was written and verified; it does not make new channels usable. Adding or changing a `board` carrier takes effect only after you restart the board, and setup says so on `stderr`. If the firmware refuses that carrier after the restart, the commands that need the document fail as `config-invalid` naming the document, the channel and the board's reason: correct the carrier or the resource conflict, run `hand device setup` again with the corrected package, and restart the board.

Move the board to another machine or CI runner and it already carries its channel aliases, baud rates and control functions (`source: board`), while a local `.hand/plugin.json` in your checkout overrides it during development (`source: local`). Use `hand device dump` to export the package back to files byte for byte.

[Package spec →](openspec/specs/product-plugin/spec.md)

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

### Programmable hardware from MicroPython

Write board actions against named rails and muxes instead of raw pin numbers: `hand.power`, `hand.debug`, `hand.mux("uart1")`, `hand.mux("uart2")` and `hand.mux("usb")`, alongside `machine.Pin`.

`hand call <FUNCTION> [ARGS]...` classifies positional arguments into booleans, `null`, numbers or strings and invokes the function on the board's persistent REPL session.

[`hand` module →](firmware/docs/hand-module.md)

</td>
<td width="50%">

```python
# actions.py: runs on the board's RP2354B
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

### Agent-native CLI contracts

Run `hand --skill` offline and any coding agent gets a complete, build-pinned manual in one shot.

Every command keeps `stdout` strictly for payload, supports `--json` for single-object output (`attach --json` streams JSONL), and reports execution errors as a single structured `kind`/`message`/`hint` JSON object on `stderr`.

[Manual contract →](openspec/specs/skill-manual/spec.md)

</td>
<td width="50%">

```bash
# Print the complete agent manual (offline, no daemon, no board)
$ hand --skill

# Pure observation: one JSON object on stdout, exit 0 even when not running
$ hand daemon status --json
{"running":false,"pid":null,"started_at":null,"endpoint":null,"protocol":null,"connections":null}

# One structured error on stderr, nothing on stdout, exit 1
$ hand daemon stop
{"kind":"daemon-not-running","message":"no daemon is running at /run/user/1000/hand-1000/daemon.sock","hint":"start one with `hand daemon start`"}
```

</td>
</tr>
</table>

---

## Hardware at a glance

One phone-sized board connects to the host over a single USB-C cable via an on-board USB 2.0 High-Speed hub (`CUB2041`), exposing the control link, USB flashing path, four UARTs and SWD debug probe simultaneously:

```text
Host PC ──(one USB-C)──► USB 2.0 HS hub ──┬──► CH344Q ───────► serial:0 - serial:3   4 native UARTs
                                          │                    └─ groups 1 and 2 switch through an SPDT per line
                                          ├──► USB 2.0 mux ──► DUT USB-A             host / product-internal
                                          ├──► RP2354B ──────► control link + MicroPython REPL
                                          │                   ► CMSIS-DAP SWD, and swd:0 on J19
                                          │                   ► 7 switched outputs
                                          └──► expansion USB-A
```

| Subsystem | On the board | Control |
|---|---|---|
| **Switched outputs (7)** | `1.8V` (1.2 A), `3.3V` (1.2 A), `5V` + controlled Type-C out (≤ 2 A), `12V` (~0.5 A), `DC1`–`DC3` pass-throughs (≤ 12 V); polyfuse + TVS per output | Boot default **OFF**; `hand.power.rail("<name>").on()` / `.off()`, `hand.power.all_off()` |
| **UART channels (5)** | `serial:0`–`serial:3` via CH344Q (1.8 V / 3.3 V / 5 V by jumper) + `swd:0` on J19 | Baud/framing in `plugin.json`; `hand.mux("uart1")` (`serial:0`) & `hand.mux("uart2")` (`serial:1`) switch `host` / `external` |
| **DUT USB 2.0** | 1× USB-A High-Speed straight-through path via 2:1 mux | Boot default `host`; `hand.mux("usb").select("host" \| "external")` |
| **SWD & `swd:0`** | On-board CMSIS-DAP probe (`SWCLK`, `SWDIO`, `SWO`, `nRESET` on J19) | Boot default `swd`; `hand.debug.select("swd" \| "uart")` switches `SWCLK`/`SWDIO` |
| **Exported IO (24 pads)** | 12× 3.3 V (`GPIO28–39`), 4× fixed 1.8 V (`GPIO12–15`), 8× ADC-capable dual-use (`GPIO40–47`) | `machine.Pin` in plugin scripts (`GPIO 12–15`, `20–47`) |

Full pinout, netlist mapping and electrical ratings: **[`doc/hardware.md`](doc/hardware.md)**.

---

<a id="faq"></a>
<details>
<summary><strong>FAQ</strong></summary>
<br />

<details>
<summary>How does a coding agent learn to use HAND?</summary>
<br />

Ask it to run `hand --skill`. The manual is compiled into the binary, needs no daemon or hardware, and covers every command group, flag and output contract. `hand --help` also places AI-agent guidance to run `hand --skill` first directly below the `Hardware Automation aNd Debugger` tagline and above `Usage:`.

</details>

<details>
<summary>Which document applies: the board's package or my local <code>.hand/plugin.json</code>?</summary>
<br />

For `hand call` and `hand download`:
- If the working directory has a `.hand/plugin.json` whose `model` matches the board's published package, HAND uses the local file (`source: local`) so you can iterate on scripts and download targets without re-running `hand device setup`.
- If no local `.hand/plugin.json` is present, HAND uses the board's `/product/plugin.pkg` (`source: board`). Since the on-board package does not store firmware images, a board-sourced `hand download` requires an explicit `<IMAGE>` path.
- If a local `.hand/plugin.json` is invalid or declares a different `model`, HAND refuses the request rather than guessing.
- Channel commands (`ls`, `read`, `send`, `attach`) always use the package published on the board.

</details>

<details>
<summary>What happens to an open <code>hand channel attach</code> when <code>hand download</code> runs?</summary>
<br />

It pauses in place rather than disconnecting. While the channel is lent to the programmer, `hand channel attach` prints timestamped `lent` / `released` / `resumed` lines on `stderr` and discards keys typed during the pause (warning once). When capture returns, the same connection continues without replaying the tail or truncating your `--record` file.

</details>

<details>
<summary>Can <code>hand download</code> run an SWD programmer without borrowing a UART?</summary>
<br />

Yes. Omit `channel` on the download target (as in the `probe-rs` example above): HAND still holds the board lease so `pre_download` and `post_download` power hooks run exclusively, leaves all UARTs capturing, and reports `channel` and `port` as `null` (`-` in text mode).

</details>

<details>
<summary>How are arguments typed and quoted in <code>hand call &lt;FUNCTION&gt; [ARGS]...</code>?</summary>
<br />

Positional arguments are classified in order: `true`/`True` and `false`/`False` (booleans), `null`/`None` (`null`), `"..."` (JSON string literal), `0x` hex integer, decimal integer, float, and anything else as a verbatim string. Decimal negative numbers (`-5`, `-0.25`, `-1e3`) pass directly; pass `--` before option-like tokens (`--device`, `-v`, `-1e-3`). To force a number-like argument to be a string, quote it as a JSON string literal (`hand call set_gain '"1.2"'` in bash/zsh/pwsh 7.3+, or `"\"1.2\""` in Windows PowerShell 5.1 / `cmd.exe`).

</details>

<details>
<summary>What is <code>swd:0</code>, and how does it share pins with SWD?</summary>
<br />

`swd:0` is the board's 5th serial channel (USB interface 4), wired to the debug header's `SWCLK` (DUT TX) and `SWDIO` (DUT RX). Those pins boot in `swd` mode; call `hand.debug.select("uart")` in a plugin script after powering the DUT to switch them to `swd:0` (`flow_control` must be `"none"`).

</details>

<details>
<summary>How many boards can one host drive at once?</summary>
<br />

`hand device …`, `hand call` and `hand download` can target a specific board via `--device <HW_ID>`. Channel commands (`hand channel ls|read|send|attach`) require a single online board so the CH344 ports map unambiguously; keep one board connected for channel work.

</details>

</details>

---

## Contributing

- `host/crates/` — Rust workspace (`hand`, `hand-daemon`, `hand-control-link`, `hand-contracts`, `hand-test-support`).
- `firmware/` — RP2354B board firmware (C, FreeRTOS, TinyUSB, CMSIS-DAP, MicroPython port); submodules live in `firmware/lib/`.
- `openspec/` — Behavioral specifications (`openspec/specs/`) and canonical wire vectors (`openspec/fixtures/`).
- `doc/` — Architecture, hardware and testing docs.

Activate the repository's git hooks once per clone:

```bash
git config core.hooksPath .githooks
```

Verify the host workspace (prefix `TMPDIR=/tmp` on Linux for short socket paths):

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps --document-private-items
```

Build and flash the board firmware:

```bash
git submodule update --init firmware/lib/pico-sdk firmware/lib/FreeRTOS-Kernel \
  firmware/lib/micropython firmware/lib/qcbor firmware/lib/debugprobe
git -C firmware/lib/pico-sdk submodule update --init lib/tinyusb
cmake -S firmware -B build/hand_rp2354b -DPICO_BOARD=hand_rp2354b && cmake --build build/hand_rp2354b -j
cmake -S firmware -B build/pico2 -DPICO_BOARD=pico2 && cmake --build build/pico2 -j
picotool load -f -x build/hand_rp2354b/hand-fw-hand_rp2354b.uf2  # or build/pico2/hand-fw-pico2.uf2 — artifacts are board-qualified: hand-fw-<board>.uf2
```

---

## Documentation

- [`doc/design.md`](doc/design.md) — process model, daemon IPC, package format and host architecture
- [`doc/hardware.md`](doc/hardware.md) — board topology, power rails, muxes and full GPIO0–47 assignment
- [`doc/testing.md`](doc/testing.md) — native Cargo verification, process cleanup and console coverage
- [`firmware/README.md`](firmware/README.md) — board firmware build and flashing guide
- [`firmware/docs/hand-module.md`](firmware/docs/hand-module.md) — the `hand` MicroPython module for plugin scripts
- [`firmware/docs/file-store.md`](firmware/docs/file-store.md) — reserved flash data region and `fs.*` store
- [`openspec/specs/`](openspec/specs/) — behavioral contracts and wire-format specifications

---

## License

HAND is released under the [Apache License 2.0](LICENSE). Copyright (C) 2026 Xiaomi Corporation. Third-party and derived components are listed in [NOTICE](NOTICE).
