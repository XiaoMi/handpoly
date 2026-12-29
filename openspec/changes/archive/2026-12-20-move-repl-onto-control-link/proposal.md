# Proposal

## Why

The MicroPython REPL is reachable only through a dedicated USB CDC interface. That costs the board two USB interfaces, and costs the daemon a second serial-port lifecycle per board — a REPL-port projection, a separately opened port, and platform-specific DTR handling — for a byte stream the control link already knows how to multiplex. Moving the REPL onto the control link as one declared channel reuses the existing stream mechanism, the daemon's capture machinery, and one transport.

## What Changes

- **BREAKING** The firmware no longer exposes a REPL CDC USB interface. The REPL byte stream becomes the board-declared channel `repl:0`, multiplexed on control stream 0 and served through the control link's existing stream methods (`stream.open` / `stream.write` / `stream.data` / `stream.configure`). Both boards (`hand_rp2354b`, `pico2`) declare `repl:0` in their static channel tables; the declaration's transport stays `uart` (byte framing), and `stream.configure` on the REPL stream is accepted with a normal response and no effect.
- **BREAKING** The USB composite device is renumbered contiguously: control CDC → interface 0/1, vendor reset → interface 2, CMSIS-DAP → interface 3, DUT UART CDC → interface 4/5. The REPL string descriptor and its endpoint allocation are removed; the host's interface-probing constants follow (control interface 0; the REPL-interface constant is gone).
- `hand call` and warm-ups keep speaking MicroPython's raw REPL with unchanged external behavior, budgets and error kinds; the daemon runs the exchange inside the board's control session over the repl stream (`stream.write` round trips), replacing the production serial-port backend.
- Users interact with the REPL only through `hand channel attach repl:0`: the daemon binds `repl:0` like any control-endpoint channel — opened at bind time, continuously captured into its ring — and attach can connect at any time, seeing REPL output including call/warm-up exchanges. While an exchange runs, the daemon refuses new user input on that channel (attachments through the existing `channel.inputRefused` notice) and recovers when the exchange ends; a call is never blocked by an attach.
- `repl:0` is not a document channel: it always opens at the transport's built-in defaults (the daemon never sends `stream.configure` for it), and a product document or cached manifest that declares a `channels` entry or an alias for it fails validation as `config-invalid` naming the document and the channel.
- The board drops REPL output, bounded, while the repl stream is closed or no host is attached, and never replays it; the boot banner is captured only while the daemon holds the stream open.
- Discovery no longer projects a REPL port; the daemon opens no REPL serial port and holds none.
- The pinned control-link vectors are updated in sync with the declarations (`describe.res.bin`'s `swd:0` interface follows the DUT UART CDC's new number).

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `device-identity`: composite interface naming — the REPL CDC is removed and the remaining functions renumber contiguously.
- `control-link`: board-port line settings and DTR rules no longer name a REPL port; the control port's scenarios stand.
- `control-link-protocol`: the firmware serves the REPL as the source and sink of control stream 0 — `repl:0` is declared by both boards, `stream.configure` on it is a no-op, and its output is dropped while closed.
- `channel-management`: `repl:0` binds, captures, reads, attaches and sends like any control-endpoint channel; input refusal during call/warm-up exchanges; document entries or aliases naming `repl:0` are refused; description validation no longer names a REPL interface.
- `device-management`: the REPL port projection is removed; the one-exchange-at-a-time REPL session and its digest rules hold over the control session instead of a serial port.
- `product-plugin`: call and warm-up exchanges travel the repl stream; the failure scenarios that named USB interface 0 or the REPL port are reworded; the warm-up trigger names the control port.
- `ipc-protocol`: scenario wording that mentions opening a REPL port.

## Impact

- Firmware: `firmware/port/` (USB descriptors and endpoint allocation, stdio bridge, control-protocol stream handling), `firmware/boards/*/board_ctrl.c` channel tables, `firmware/src/main.c`, board static assertions.
- Host: `host/crates/daemon` — discovery projections and constants, the control session's call/warm-up turns, the REPL backend and its factory, the channel manager/worker for `repl:0` capture and input refusal.
- `openspec/fixtures/control-link/`: `describe.res.bin` regenerated through `generate.py`; no other vector changes.
- `doc/`: the USB function table and the REPL/call/discovery design prose.
- No new dependencies are expected; the root `Cargo.toml` / `Cargo.lock` change only if a task requires one.
- Board-level behavior (REPL interaction, banner, attach) is verified on hardware only when a board is attached; otherwise it is reported Not verified per the repository rules.
