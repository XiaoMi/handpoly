# Proposal

## Why

Some channels have no USB interface to live behind. A transport such as SWO or
SEGGER RTT is produced by the firmware itself, and a product that wires a board's
spare UART to arbitrary pins would need a second CDC interface the RP2350 cannot
spare: 16 endpoints, 11 used, one CDC slot at most. Carrying such a channel's
bytes on the control link as a multiplexed stream gives every channel one capture
lifecycle — `read`, `send`, `attach`, alias, ring, states — without touching the
USB descriptor, and makes the endpoint, not the transport, decide how bytes reach
the host.

This is the second of three changes. It builds on `rebuild-channel-model`'s
declaration and channel table; `instantiate-board-carriers` then lets a product
document declare a channel on a board's spare peripheral.

## What Changes

- **BREAKING** (wire): a declaration's `endpoint` gains `type: control` with a
  `stream` number, and `board.describe` may declare such a channel. A `usb`
  endpoint keeps carrying only the byte-stream transports.
- The control-link method set grows with `stream.open`, `stream.close`,
  `stream.configure` and `stream.write`, each answered with one response; the
  board emits `stream.data` frames for a byte-stream transport and
  `stream.record` frames for a record transport, carrying no `id`. The canonical
  vectors gain `stream-open.req.bin`, `stream-open.res.bin` and `stream-data.bin`.
  The protocol stays `1`: nothing has shipped since `rebuild-channel-model`.
- The firmware multiplexes stream frames with request responses under bounded
  service: each stream owns one fixed buffer, the io task moves a bounded amount
  per round and alternates whole frames, so neither a transfer nor a stream
  starves the other. A full buffer drops.
- The daemon routes a stream frame to the channel bound to its stream, opens the
  stream at bind with the entry's settings, writes `send` and attachment input
  through `stream.write`, and takes only that channel `offline` when the session
  drops or the board refuses the stream; it reopens when the session returns.
- A control-endpoint channel cannot be lent: `channel.lend` and a `download`
  target naming one fail as `config-invalid`, because there is no port to hand
  over. Its UART is firmware-driven, so it accepts `flow_control: none` only.
- The DUT UART pump is generalized to a per-channel instance. The `pico2` board
  declares one control-endpoint UART, `uart:0`, on its free UART (UART1, GPIO
  4/5) so that the stream path runs on hardware; `instantiate-board-carriers`
  replaces that entry with a carrier.
- `hand channel ls` shows a control-endpoint channel like any other row; no
  endpoint, stream or control-link wording reaches the CLI.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `control-link`: the `control` endpoint; the stream methods; the
  `stream.data`/`stream.record` frames; a frame without an `id` is routed, not
  ignored; the stream vectors.
- `control-link-protocol`: dispatch of the stream methods; bounded service with
  one fixed buffer per stream; frames emitted from the channel table;
  whole-frame alternation on the output.
- `channel-management`: attribution of a `control` endpoint, the control-endpoint
  capture path, its `offline`/reopen behaviour, the lend and download refusals,
  one stream per channel.
- `mcu-target`: a control-endpoint UART channel is driven by the board; the
  `pico2` declares one.

## Impact

- **Wire**: methods and frames added under protocol `1`; daemon and firmware are
  rebuilt together.
- **Firmware**: `port/ctl_proto.c` (stream methods, frames), `port/ctl_link.c`
  (output alternation, byte quota), a per-stream buffer module,
  `port/swd_uart_hw_rp2350.c` and `swd_uart_bridge.c` (instance and pins per
  channel entry), `boards/pico2/board_ctrl.c` (the `uart:0` entry),
  `src/main.c` (pump every open stream).
- **Host**: `crates/control-link/src/` (stream types, frame router,
  `StreamSink`), `crates/daemon/src/control/` (the sink and stream turns),
  `channel/attribution/`, `channel/manager/` (the control-endpoint source), the
  lend and download paths.
- **Fixtures**: three new control-link vectors; the README updated.
- **Docs**: `doc/design.md` §1.3 (the two endpoint kinds, the stream path),
  `firmware/docs/dual-core.md` (the io round's stream work and its measured
  bound).
- **Verification**: host gates on Linux; both boards build; a `pico2` board run
  with GPIO4 wired to GPIO5 through `ls/send/read/attach`, and a measurement that
  a 40 KB `fs.put` does not stop capture and that a `ping` under stream load
  answers within its budget.
