# Design

## Context

See proposal.md for motivation. This change builds on
`add-hand-board-module`, which introduces the `hand` module and closes the
board control pins. The current state that shapes the approach:

- The DAP worker task (core 0) owns the SWD lines. It claims a PIO state
  machine and the program on `DAP_Connect`, and releases everything to
  high-Z on `DAP_Disconnect`, on every session epoch change (USB reset or
  interface reopen), and on abort or deadline (`src/dap/probe.c`). The
  connection state is private to that task.
- Seven places in the SWD backend reconfigure or drive GPIO16/17: worker
  start, epoch change, abort and deadline, `DAP_Disconnect`, a `DAP_Connect`
  for a non-SWD port (which releases on its way to answering disabled),
  connect failures, and `DAP_SWJ_Pins`. None knows about another owner.
- The io task (core 0) runs TinyUSB, the REPL pumps and the control link, and
  sleeps for at most one tick when idle (`src/main.c`). It is the only task
  that may call TinyUSB.
- Cross-core traffic is either an SPSC byte ring or a single-word publication
  with an odd/even sequence (`port/ipc.h`, `port/stdio_bridge.c`). Core 1 runs
  no IRQs and no FreeRTOS.
- USB today: two CDC instances (REPL on interfaces 0/1, control on 2/3), the
  reset interface on 4, CMSIS-DAP on 5; endpoints up to 0x85; static asserts
  pin the two-instance shape (`port/usb.c`, `port/tusb_config.h`). The host
  binds REPL and control link by interface number, 0 and 2
  (`hand/crates/daemon/src/discovery.rs`).
- RP2350 facts: GPIO16 is UART0 transmit and GPIO17 UART0 receive, and neither
  can be the other direction. A pad's function select decides which
  peripheral reaches the line. The PL011 receive FIFO is 32 deep (datasheet;
  not verifiable in this repository). TinyUSB starts every CDC instance at
  115200 bit/s, 8 data bits, no parity, 1 stop bit.

## Goals / Non-Goals

**Goals:**

- Exactly one owner of the two lines at any instant, with every change of
  owner decided in one place.
- A script switch that either completes or says why, and never leaves the
  script guessing after a refusal.
- A byte path that cannot slow down the rest of core 0.
- Nothing new for a DAP host to wait on while the function is `swd`.

**Non-Goals:**

- Host-side control or status of the function.
- Counting dropped bytes, flow control, an interrupt-driven receive path.
- Any interlock between the function and DUT power.
- SWO.

## Decisions

- **D1 — The DAP worker is the only executor of changes to the lines.** It
  alone knows whether an SWD connection is open, and it already serializes
  everything that touches the probe, so a `DAP_Connect` and a pending
  `select` cannot interleave without a new lock. The io task notices a pending
  request and wakes the worker with the existing worker kick. Alternative
  rejected: the io task executes the transition behind a compare-and-set owner
  word shared with the worker. Two tasks would then touch probe hardware, and
  the non-SWD `DAP_Connect` path would need the same guard anyway.

- **D2 — Request and reply are two single-word publications with an odd/even
  sequence**, the pattern the Ctrl-C selector already uses. Core 1 waits with
  the VM poll hook, so Ctrl-C stays reachable, and gives up after 1 second —
  well above the longest interval the io task is not scheduled (a file-store
  write, about 130 ms). A timed-out request is not withdrawn: it may still be
  served, and `hand.debug.state()` is the answer. Alternative rejected:
  withdrawable requests, a third word plus a rule for the worker. That is
  protocol for a case that only arises when core 0 is wedged.

- **D3 — One function word on core 0, written only at a transition and at
  reset.** Nothing derives it: not the session epoch, not the serial port's
  DTR state, not a soft reset. That is what "only a script or a reset changes
  it" takes.

- **D4 — The peripheral is readied before it gets the pads, and loses the
  pads before it is stopped.** To `uart`: enable the serial port first, so its
  transmit line already sits at the idle high, then select its function on the
  two pads. Back to `swd`: return the pads to the idle high-Z state first,
  then disable the port. The pad's function select decides which peripheral
  reaches the line, so this order keeps one driver per line and never shows a
  level other than the idle one. The SWD backend then claims the lines on the
  next `DAP_Connect`, as today.

- **D5 — Every release path in the SWD backend becomes conditional on the
  function.** In `uart` none of the seven places named in the context may
  touch the lines, and a refused `DAP_Connect` must answer disabled without
  reaching the release it goes through today. Because the worker is the single
  executor, these checks need no locking.

- **D6 — The bridge runs in the io task, once per round, bounded both ways.**
  DUT to host: take what the UART holds, write it into the CDC transmit FIFO,
  stop when that FIFO is full. Host to DUT: take from the CDC only what the
  UART transmit FIFO can take. No wait on either side. The CDC FIFO (256
  bytes) is the only buffer on top of the UART's own. While the function is
  `uart` and the host has not opened the port, the receive side is drained and
  discarded. Alternative rejected: a UART receive interrupt with a ring
  buffer. It would put a second byte path on core 0 and is deferred together
  with drop accounting.

- **D7 — A third CDC instance, appended after CMSIS-DAP**: interfaces 6 and
  7, endpoints 0x86, 0x06 and 0x87, string `UART`. Appending leaves
  interfaces 0/2/4/5 and both MS OS 2.0 descriptor subsets unchanged, so the
  host's REPL and control lookups and the WinUSB binding of the DAP interface
  are untouched. Cost: one more set of per-instance CDC FIFOs (2 × 256 bytes)
  and endpoint buffers. Alternative rejected: inserting the instance between
  the control CDC and the reset interface. It renumbers four interfaces on
  both sides of the USB link.

- **D8 — Line coding is validated in one place and kept in one place.** It
  arrives in the io task. The bridge accepts 5–8 data bits, 1 or 2 stop bits,
  none, odd or even parity and a non-zero bit rate, keeps the latest accepted
  coding, and applies it whenever the port is enabled; the worker applies the
  stored coding when it enables the port. An excessive bit rate is clamped by
  the SDK rather than refused, which is the accepted behavior. The receive pad
  gets a pull-up when the port is enabled, so an open input reads idle.

- **D9 — `machine.Pin` refuses 16 and 17 in the same check that refuses
  0–11.**

- **D10 — Three recognizable errors.** `ValueError` for a function name the
  module does not provide, `OSError(EBUSY)` when an SWD connection is open,
  `OSError(ETIMEDOUT)` after the 1 second bound.

- **D11 — No drop accounting.** By decision. The UART's overrun flag could
  count events later; nothing here precludes it.

- **D12 — The target reset line is not part of the function.** The
  `hand.debug` reset calls behave the same in both functions.

## Risks / Trade-offs

- [A board left in `uart` by a lost script refuses every `DAP_Connect` until
  a script switches back or the board resets] → accepted by decision;
  `hand.debug.state()` is the diagnosis, and the reset paths (USB reset
  interface, watchdog, power cycle) restore `swd`. The module documentation
  says so.
- [Transmit idle high into an unpowered DUT may feed it through its input
  protection — roughly 26 mA through the 100 Ω series resistor by estimate] →
  documented as "power the DUT before switching"; hardware confirmation
  pending.
- [Polled transfer: about 320 kbit/s is the ceiling for a continuous stream,
  and bytes that arrive while the io task is busy (a file-store write, about
  130 ms) or the port is closed are lost without a count] → accepted;
  115200 bit/s is the comfortable rate. Documented, and the on-board group
  records what the bench measures.
- [A timed-out or interrupted `select` may still take effect] →
  `hand.debug.state()` resolves it; documented.
- [DAP tools print their own error when `DAP_Connect` is refused] → recorded
  on the bench so users can recognize it.
- [The PL011 receive FIFO depth is a datasheet figure] → measured on the board
  before any throughput number is documented.
- [This change's deltas modify requirements that `add-hand-board-module`
  introduces or renames] → implement and archive in order; this change
  validates once that one is archived.

## Migration Plan

`add-hand-board-module` lands first. Inside this change: the mode and its
refusals, then the CDC interface and the bridge, then the script surface and
the `Pin` closure, then the documentation. Rollback is a revert; no state
persists, and a board reset always yields `swd`.
