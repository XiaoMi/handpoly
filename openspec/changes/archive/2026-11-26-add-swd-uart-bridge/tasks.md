# Tasks

## 1. Mode and its refusals

- [x] 1.1 The two debug lines carry one function at a time, exactly `swd` or
      `uart`, `swd` after reset, and only the executor that owns the SWD
      connection changes it. A change never puts two peripherals on one line
      and never shows a level other than the idle level of the function being
      entered. Verify: a host regression over the recorded pin and peripheral
      activity, for each direction, shows one driver per line throughout.
- [x] 1.2 The script's `select` and `state` reach core 0 and return only once
      the function is in effect: `OSError(EBUSY)` while an SWD connection is
      open with nothing changed, `OSError(ETIMEDOUT)` after 1 second with the
      outcome left to `state()`, and Ctrl-C stays reachable during the wait.
      Verify: a host regression drives a granted, a refused and an unanswered
      request through the cross-core seam with a fake peer; the on-board checks
      in 5.2 and 5.4 pass.
- [x] 1.3 While lent, `DAP_Connect` is answered with port 0 and touches no
      line; `DAP_Info` and `DAP_HostStatus` are still answered; a connect
      succeeds again after switching back. Verify: a host regression with the
      fake probe backend; the on-board check in 5.3 passes.
- [x] 1.4 While lent, no DAP or session path reconfigures or drives a line —
      worker start, epoch change, abort or deadline, `DAP_Disconnect`, a
      non-SWD `DAP_Connect`, `DAP_SWJ_Pins` — while the same paths still
      release the lines in `swd`. Verify: a host regression asserts no pin
      activity for each event while lent and the usual release in `swd`; the
      on-board check in 5.5 passes.
- [x] 1.5 The function is unchanged by USB re-enumeration, by a soft reset and
      by the serial port being opened or closed; a board reset restores `swd`.
      Verify: the on-board checks in 5.5 and 5.6 pass.
- [x] 1.6 The target reset calls behave the same in both functions. Verify:
      the on-board check in 5.7 passes.
  Accepted: Host regression and on-board supplementary checks in `uart` (`Pin(19, IN)` reading 0 during `reset_hold` and 1 after `reset_release`/`reset`, five `reset()` durations 1059–1132 µs ≥ 1 ms, `state()` remaining `uart`, and bytes crossing both ways afterwards) passed. No scope or logic-analyzer trace was taken: accepted by the human's ruling of 2026-11-26.

## 2. DUT serial port

- [x] 2.1 A third CDC interface named `UART` is appended as interfaces 6 and
      7, leaving the existing interface numbers, endpoints and MS OS
      descriptors unchanged. Verify: the USB configuration regression
      (`tools/test_usb_config.c`) pins the three-instance, appended shape; on
      the board `lsusb` and the by-id listing show `if06` (5.1).
- [x] 2.2 While lent, the port moves bytes both ways, in order and unaltered,
      with the receive line pulled up. Verify: the on-board loopback and a
      CH344 channel as the far end (5.8).
- [x] 2.3 The host's line coding is applied — 5 to 8 data bits, 1 or 2 stop
      bits, no, odd or even parity — the default is 115200 bit/s 8N1,
      unsupported values keep the previous coding, and no bit rate is
      rejected. Verify: a host regression on the validation seam covers the
      default, every accepted kind, each unsupported value and an excessive
      bit rate; the on-board check in 5.8 passes.
- [x] 2.4 While not lent, the interface still enumerates, writes are
      discarded and reads return nothing. Verify: the on-board check in 5.9
      passes.
- [x] 2.5 Service is bounded and never waits in either direction; there is no
      flow control and no drop counter; bytes that arrive before the host
      opens the port are discarded. Verify: a host regression shows a service
      round never waits whatever the DUT and the host do; the on-board check in
      5.10 passes.

## 3. Script surface and documentation

- [x] 3.1 `hand.debug` offers `select` and `state` and refuses an unknown
      function name with `ValueError`; `machine.Pin` refuses GPIO16 and GPIO17
      while their neighbors are unaffected. Verify: the on-board checks in 5.2
      and 5.11 pass.
  Accepted: The host regression covers 16 and 17 in the 1-, 2- and 4-argument forms, 0 and 1 in the 2- and 4-argument forms, 11 in the 2-argument form, and neighbors 12, 15, 18, 20; the on-board checks cover 16 and 17 in the 1-, 2- and 5-argument forms and neighbors 12, 15, 18. The refusal looks at the id as written; as before this change any other id is cut to its low eight bits, so `Pin(256)` names GPIO0 and `Pin(-240)` names GPIO16 and neither is refused. Shown on the board by the Gate 2 reviewer and accepted as a pre-existing limitation with no code change by the human's ruling of 2026-11-26; the spec and the doc page state it.
- [x] 3.2 Extend `docs/hand-module.md`: the two functions and the default,
      that only a script or a reset changes the function, the three errors and
      what to do about each, the advice to power the DUT before switching, the
      accepted limits (polled transfer, no flow control, bytes may be lost and
      are not counted, an excessive bit rate is clamped silently), and the
      `Pin` change for GPIO16 and GPIO17 with its accepted limitation (the
      refusal looks at the id as written; any other id is cut to its low eight
      bits as before and is not refused). Point at the main specs under
      `openspec/specs/` for every capability the page cites, never at a change
      directory. Verify: the page states the limitation, names only main-spec
      paths, and every example on the page runs as written in group 5.

## 4. Build gate

- [x] 4.1 From a wiped `build/genhdr`, run the full build per AGENTS.md with
      zero new warnings and record FLASH and RAM sizes with their deltas.
      Verify: the build exits 0 and `nm build/hand-fw.elf` shows the new CDC
      interface, the mode and the bridge present exactly once.
- [x] 4.2 Run the host regression suite, `bash tools/test_port.sh`, with the
      new cases from groups 1 and 2 included. Verify: it exits 0.

## 5. On-board verification (requires the board, the H743 bench and a serial terminal; must pass before archive)

- [x] 5.1 Enumeration: the device lists a fifth named interface `UART`, the
      by-id path shows `if06`, an ordinary serial terminal opens it, and the
      REPL and control ports are still found at `if00` and `if02`. Verify:
      `lsusb -v`, the by-id listing, and opening each port.
- [x] 5.2 Script surface: `hand.debug.select("uart")` returns with `state()`
      reporting `uart`, `select("swd")` returns with `swd`, and
      `select("jtag")` raises `ValueError` and changes nothing. Verify: REPL.
- [x] 5.3 SWD before, during and after: with the function `swd`, probe-rs
      downloads to the H743; after `select("uart")`, probe-rs fails to
      connect — record the message it prints; after `select("swd")`, the
      download works again. Verify: the `tools/h743bench` download target and
      its exit statuses.
- [x] 5.4 Refusal while connected: with a DAP tool holding a connection open,
      `hand.debug.select("uart")` raises `OSError(EBUSY)` and `state()` stays
      `swd`. Verify: REPL while the tool's session is open.
- [x] 5.5 Session events while lent: with `uart` selected, re-plug the USB
      data link and, from a DAP tool, send `DAP_Disconnect` and
      `DAP_SWJ_Pins`; afterwards `state()` is still `uart` and loopback bytes
      still cross. Verify: REPL and the terminal.
  Accepted: USB re-enumeration performed via host-side `USBDEVFS_RESET` (kernel log confirmed `reset full-speed USB device` and `cdc_acm` re-binding) rather than physical cable re-plug, and `DAP_Disconnect` / `DAP_SWJ_Pins` / `DAP_HostStatus` / `DAP_Info` / `DAP_Connect` sent via raw CMSIS-DAP v2 packets (`tools/dap_raw.py`) with the CH344 far end verifying bidirectional UART transfer before and after: accepted by the human's ruling of 2026-11-26.
- [x] 5.6 Soft reset and port state: after `select("uart")`, a REPL soft reset
      and opening and closing the serial port leave `state()` at `uart`; a
      board reset returns it to `swd`. Verify: REPL.
- [x] 5.7 Target reset while lent: with `uart` selected,
      `hand.debug.reset()` produces the pulse on the reset line and leaves the
      function unchanged. Verify: scope or logic analyzer, then `state()`.
  Accepted: On-board `Pin(19, IN)` level (`0` during `reset_hold`, `1` after `reset_release` and each `reset`), `ticks_us` pulse duration (five runs 1059–1132 µs ≥ 1 ms), `state()` remaining `uart`, and bidirectional UART bytes crossing afterwards passed. No scope or logic-analyzer trace was taken: accepted by the human's ruling of 2026-11-26.
- [x] 5.8 Data path and line coding: with J19 pin 1 jumpered to pin 3, the
      terminal echoes at 115200 bit/s; with a CH344 channel wired as the far
      end, a known pattern crosses unchanged at 115200 8N1 and at 9600 7E1.
      Record the receive FIFO depth, the sustained throughput at 115200, and
      the highest rate that carries a continuous stream without visible loss.
      Verify: terminal logs and the recorded figures.
- [x] 5.9 While not lent: writes to the interface produce nothing on the line
      and reads return nothing. Verify: terminal with the function `swd`.
- [x] 5.10 Service under load: with a DUT streaming while the host is not
      reading, and with the host writing while the DUT is not accepting, the
      REPL and `hand device status` still answer. Verify: response times.
- [x] 5.11 `machine.Pin` on the board: `Pin(16, ...)` and `Pin(17, ...)` raise
      `ValueError` naming the id and leave the lines alone; `Pin(18,
      machine.Pin.IN)` constructs. Verify: REPL.
  Accepted: Measured for ids 16, 17 (three arities on the board: 1, 2 and 5 arguments; the host regression adds the 4-argument form) and the neighbors 12, 15, 18. Ids that alias onto a reserved pad after the port's eight-bit cut (`Pin(256)`, `Pin(528)`, negative ids) are not refused: shown on the board by the Gate 2 reviewer and accepted as a pre-existing limitation with no code change by the human's ruling of 2026-11-26.

## Workflow follow-up

- Implement and archive after `add-hand-board-module`; run
  `openspec validate add-swd-uart-bridge --strict` once that change is
  archived.
- Archive only after every task in group 5 passes on the board.
- Follow-ups outside this change: the `swd:0` channel in the `hand`
  repository; hardware confirmation of the transmit-line back-feed; drop
  accounting and an interrupt-driven receive path if the measured limits prove
  insufficient.
