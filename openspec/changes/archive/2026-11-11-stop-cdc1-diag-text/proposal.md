# Proposal

## Why

Once a second the firmware formats three diagnostic text lines and writes them
raw to the control CDC port. The wire format that owns that port — hand's
`control-link` capability — allows no text outside a frame and delivers
diagnostics as a framed `diag` event, so this dump is a stopgap. It also
misleads: two board tools parse that text for state, which the same spec says no
host may do. Removing the dump now, and the tool dependence with it, leaves the
link silent until framing exists.

## What Changes

- `hand_core1_diag_tick()` stops formatting and emitting. It samples the same
  seven counters that are not already permanent into one firmware-resident
  record, once per second, exposed by a getter; the DAP worker's twelve counters
  stay where they are, in `hand_dap_stats`. The three lines (`[core1] hb=…`,
  `[dap] wstk=…`, `[dap] stats …`) no longer leave the firmware.
- **BREAKING** for the two board tools that read the port:
  `tools/test_waits.py` and `tools/test_parallel_budget.py` lose the diagnostic
  parser, the control-port descriptor, the `--control` flag, and every assertion
  that depended on those numbers (`drop` delta, `c0v`, `stk`, delivered bytes).
  What never read the lines stays: the flood's VM-time budget and, in the
  parallel tool, the CPU-loop control and the pyOCD stress run.
- Firmware code writes nothing to the control link. The whole-output serializer
  in `port/ctl_link.c` keeps its host tests but has no producer until framing
  lands.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `control-link-transport`: adds a requirement that the firmware SHALL NOT write
  anything to the control link outside a message of the wire format, so a
  diagnostic sample is recorded in firmware memory instead of being dumped as
  text. This is the rule hand's `control-link` already states from the host
  side; nothing in this repository enforced it.

## Impact

- `port/core1.c`, `port/core1.h`: the tick samples instead of printing; new
  record type and getter.
- `tools/test_waits.py`, `tools/test_parallel_budget.py`: parser, control-port
  plumbing and dependent assertions removed.
- Coverage loss, accepted: nothing on a board proves any more that a REPL flood
  actually stalls the stdio bridge, because the drop counter was that proof. The
  VM-time budget assertion still catches a latched-write stall. Likewise no test
  here would notice a reintroduced unframed write; the guard is that no producer
  of the serializer entry point exists. Both gaps close when the framed `diag`
  path returns.
- `port/usb.h`, `src/main.c`, `src/dap/dap_stats.[ch]`: the comments that named
  the removed line, or a core-0 reader of the DAP counters, rewritten so they no
  longer claim a consumer that is gone, plus a whole-file `clang-format` pass on
  `src/main.c` and `src/dap/dap_stats.h` that the repository's pre-commit gate
  requires of any file it touches (no semantic change).
- Untouched: `port/usb.c`, `port/ctl_link.[ch]` (serializer and its 73 host
  checks), the REPL path, `tools/test_ctl_link.c`. Memory cost is the record
  itself, under 100 B of `.bss`.
