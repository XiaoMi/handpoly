# Design

## Context

Today the REPL is USB CDC interface 0 (`HAND_USB_ITF_CDC_REPL`), driven by `firmware/port/usb.c` primitives (`hand_repl_*`) that `firmware/port/stdio_bridge.c` pumps between core 0 and the VM's stdio HAL on core 1. The daemon opens it as a second serial port per board: discovery projects a REPL port (`project_repl_map`, `REPL_INTERFACE = 0`), and `SystemRepl` opens that port at 115200 8N1 with DTR asserted, feeding the raw-REPL framing in `daemon/src/repl/mod.rs` (`ReplBackend` over `Read + Write`).

The control link already multiplexes byte streams: the firmware keeps one fixed `stream_buf` per declared control-endpoint channel (`ctl_proto.c` `stream_state`), emits `stream.data` frames from the io-task round (`hand_ctl_proto_stream_pump`), applies `stream.configure` to a UART peripheral, and answers `stream.write` with the count a peripheral took. The daemon's channel manager already binds such channels: a `StreamSource` opens/configures/writes streams and binds a `StreamRoute` that receives `stream.data` frames from the control session's sink (`SessionSink` → `StreamRoutes`), with a channel worker feeding the ring and writing `channel.send` bytes through `stream.write`.

The raw-REPL exchange itself (`Ctrl-A`, soft reset, script, `Ctrl-D`, `OK<stdout>\x04<stderr>\x04`, `Ctrl-B`) is transport-agnostic framing over `Read + Write`; the call/warm-up turns already take a `ReplBackendFactory` seam that tests replace.

## Goals / Non-Goals

**Goals:**
- One transport: the REPL travels control stream 0; the REPL CDC interface, its descriptor string and its endpoint allocation disappear; the remaining USB functions renumber contiguously.
- One capture path: the daemon binds `repl:0` like any control-endpoint channel, so attach/read/send work on it and a call's exchange output is visible to attachments.
- Keep the raw-REPL framing, budgets, digest rules and every external command behavior unchanged.

**Non-Goals:**
- No new board protocol method (no `vm.exec`); no change to the wire format, the method set, or the exchange budgets.
- No change to other channels' binding, capture, lease or lending behavior; `repl:0` cannot be lent (existing control-endpoint rule).
- No mux/loopback or package-driven REPL configuration; `repl:0` is not a document channel (settled: entries for it are refused as `config-invalid`).

## Decisions

- **The REPL stream is a firmware stream variant, not a UART instance.** The channel table gains one `repl:0` entry per board with `endpoint = {type: control, stream: 0}` and no peripheral. `stream_find`/`stream_open` for stream 0 bind the state to the stdio bridge instead of a `hand_uart_hw_port_t`: `stream.write` pushes into the VM's stdin ring and answers what the ring took (no silent drop on the write path; the interrupt character is still extracted out of band by the pump), and the stdout pump pushes the VM's output ring into the stream's `stream_buf` only while the stream is open, so a closed stream or a detached host drops output behind the existing bounded rings and never replays it. `stream.configure` runs the existing member/type/range checks and skips the peripheral apply — the checks are transport-level (baud 1..u32max, data bits 5–8, stop 1–2, parity enum), so no new validation vocabulary is needed. Alternative considered: teaching `stream_write` to detect "no peripheral" states — rejected because an explicit source/sink kind keeps the DUT-UART path untouched.

- **The daemon's REPL backend runs inside the control session's turn, not on a second port.** `SystemRepl` and the serial `ReplBackendFactory` are removed; the production factory becomes a control-session-backed one whose `ReplBackend` sends `stream.write` requests and consumes `stream.data` frames routed to it. A call/warm-up turn executes its framing inline on the session's turn executor (writing link frames directly), so a `stream.write` never queues as a second turn and deadlocks nothing; the one-request-outstanding rule holds because the exchange's own writes are the only outstanding requests during the turn, and every other turn for that board waits in arrival order as today. Partial takes are handled by chunked writes that retry the remainder until the step's deadline, keeping the existing 1 s / 5 s / 1 s bounds meaningful; a persistent zero-take ends the turn as `Offline` at the deadline. Tests keep scripting the same framing through the existing `ReplBackend` seam.

- **One route, two consumers: capture always, exchange framing while it lasts.** The repl stream's `StreamRoute` is a tee: every `stream.data` frame is appended to the channel ring (so `read`/`attach`/`--record` see the exchange, including its raw-REPL bytes) and, while a call/warm-up exchange holds the session, delivered to that exchange's framing sink. Alternative considered: pointing the route solely at the active exchange — rejected because capture must survive clients and exchanges independently, which is what makes attach-during-exchange work.

- **The exchange holds a daemon-internal reservation of `repl:0`.** The channel worker marks the reservation for the exchange's duration: attachment input is refused through the existing `channel.inputRefused` paused-input machinery (at most one notice per exchange), `channel send` fails exactly as a reserved-channel send does today (`channel-lent` naming the exchange, no queueing, no worker write), the channel's reported state stays `capturing`, and no `channel.lease` notification fires. Settled by the orchestrator from alignment 2A: the reservation is spelled as a reservation, not a lent lease, and no error kind is added.

- **Entries for `repl:0` are refused, not ignored.** A document/manifest `channels` entry or alias naming `repl:0` fails validation as `config-invalid` naming document and channel, judged before the transport-member judgment at both the bind-time and setup-time points; the board still binds at built-in defaults and only document-needing commands fail (settled by the orchestrator). The daemon never sends `stream.configure` for `repl:0`; it opens at the transport's built-in defaults.

- **USB renumbering is one header edit plus its dependents.** `hand_usb_itf.h` becomes `CDC_CTL = 0`, `RESET = 2`, `DAP = 3`, `UART = 4`, `COUNT = 6`; the REPL CDC and its string descriptor (`HAND_USB_STR_CDC_REPL`, `HAND_USB_NAME_REPL`) are removed from `usb.c`/`usb_desc.h`/`tusb_config.h` endpoint allocation. The board static asserts and `ctl_proto_vector_check.c` follow automatically because they name the constants, not numbers. The host's `CONTROL_INTERFACE` becomes 0 and `REPL_INTERFACE` plus `project_repl_map`/`repl_ports` are deleted; the daemon opens no REPL port anywhere. Because the vector check encodes `swd:0` at `HAND_USB_ITF_UART` and compares `describe.res.bin` byte for byte, the fixture is regenerated with `interface: 4` (the only pinned describe value that changes; `serial:0`'s attached-device interface 0 is the CH344's own and does not move), and the host round-trip test's pinned value follows.

- **Warm-up triggers shrink to the control port.** With no REPL interface to enumerate, the warm-up and publish-warm triggers key on the control port alone; the trigger set (sweep, `device.status`, publish) is otherwise unchanged.

## Risks / Trade-offs

- [A call now holds the control session for up to ~8 s (1 + 1 + 5 + 1 s), so `device.status`/provision for that board queue behind it] → This is the existing serialization model ("requests for one board are served one at a time"); budgets and kinds are unchanged, and no new interleaving is introduced.
- [The repl stream shares the control link's output arena with request answers, so a chatty REPL can delay or drop frames under the existing bounded-service rules] → The io-task round quota, whole-frame serialization and drop-when-full rules already govern this; the daemon's ring absorbs bursts and the banner is best-effort by the settled default assumptions.
- [Raw-REPL bytes become visible to `channel read`/`attach`/`--record` on `repl:0`, including framing bytes and exchange output] → That is the settled 2A behavior; recording continues to exclude local input, and refused input is never captured.
- [Larger firmware-facing surface touched at once (descriptors, stream plumbing, stdio bridge)] → The firmware half has no host suite; the change is verified by the CMake build plus the board run when a board is attached, and the vector check pins the describe answer.
- [Fixture regeneration must land with the firmware change or the vector check and host tests fail] → One task regenerates `describe.res.bin` via `generate.py --check` and updates the host test's pinned value in the same task as the renumbering.

## Migration Plan

Firmware and host deploy together (same-build daemon/CLI/board boundary, protocol version unchanged at 1). A board flashed with the new firmware exposes no REPL CDC interface; an older daemon cannot open a REPL port for it and the new daemon never tries. Rollback is re-flashing the previous firmware and reverting the host; no persisted state (rings, digests, bindings) carries meaning across the swap.

## Open Questions

None. The two points not settled by the alignment — the `channel send` refusal during an exchange and the treatment of document entries for `repl:0` — were answered by the orchestrator and are recorded in the report and in the channel-management delta.
