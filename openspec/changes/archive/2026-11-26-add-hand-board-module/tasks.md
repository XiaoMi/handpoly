# Tasks

## 1. Board facts

- [x] 1.1 Settle which of GPIO2 and GPIO3 carries SW5V and which carries
      SW12V — from the netlist, or on the board by observing which switch
      enable each pin drives — and record the evidence in the task report.
      Verify: the rail mapping used by the module and the module documentation
      both agree with that record.

## 2. `hand` module

- [x] 2.1 Provide the `hand` module with exactly the module-provided API the
      `micropython-hand` spec defines (`power`, `debug`, `uart_mux`, `usb_mux`).
      Interpreter-provided attributes retain normal behavior and are not
      additional API names. Verify: on the board, `import hand` resolves those
      four names, `hand.adc` raises `AttributeError`, and `hand.__dict__` and
      `hand.__class__` retain normal interpreter behavior.
- [x] 2.2 Power rails: the seven named rails switch and report by name,
      `all_off` switches every rail off, and an unknown or non-string name is
      refused with `ValueError` before any rail changes. Verify: a host
      regression covers every accepted name, both refusals and `all_off`, and
      the on-board checks in 5.2 pass.
  Accepted: Host regression and the on-board `state()`, pad-level and output-enable checks passed, the H743 answering as the 3.3 V witness. The six other rail outputs and the controlled Type-C output were not measured: accepted by the human's ruling of 2026-11-25.

- [x] 2.3 Target reset: `reset` holds the line low for at least 1 ms and then
      releases it, `reset_hold` and `reset_release` drive and keep the level,
      and a pending interrupt cannot cut the pulse short. Verify: a host
      regression case shows the pulse completes with an interrupt pending, and
      the on-board timing check in 5.3 passes.
  Accepted: The host case with a pending interrupt and the on-board timing (about 1009 µs low per pulse) passed. No scope trace was taken: accepted by the human's ruling of 2026-11-25.

- [x] 2.4 UART mux: two addressable groups with `host` and `external`; other
      states are refused with `ValueError`, other indices with `IndexError`,
      assignment with `TypeError`. A group's two select pins are never driven
      equal, from the first drive after boot onwards. Verify: a host regression
      covers each acceptance and refusal, and asserts on the recorded pin
      activity that no group is ever driven with equal levels.
- [x] 2.5 USB mux: `host` and `external` produce the pin levels the spec
      states, and other states are refused with `ValueError` without changing
      the pin. Verify: a host regression covers the acceptance and the refusal,
      and the on-board check in 5.4 passes.
  Accepted: The host regression and the on-board pin checks passed. The logic-analyser trace of 5.4 was not taken and its USB-enumeration half was not measured: both accepted by the human's rulings of 2026-11-25.

- [x] 2.6 Defaults and persistence: nothing is driven at boot, `state()`
      answers the hardware default until a script acts, and a soft reset
      changes no switched state. Verify: a host regression starts from the
      hardware defaults and keeps them across a simulated soft reset, and the
      on-board checks in 5.1 and 5.6 pass.
- [x] 2.7 Calls need no host: every call applies its effect and returns
      without waiting for the host or the USB links. Verify: the on-board check
      in 5.6 passes.
- [x] 2.8 Document the module for plugin authors in `docs/hand-module.md` and
      link the page from the README: names, states and encodings, hardware
      defaults, which exception each mistake raises, the definition of `debug`
      (the DUT debug header: SWCLK, SWDIO and nRESET), and that the `5v` rail
      also carries the controlled Type-C output. Verify: every example in the
      page agrees with the `micropython-hand` spec and runs as written in
      group 5.

## 3. `machine` narrowing

- [x] 3.1 `machine.Pin` refuses GPIO0–11 with a `ValueError` naming the id,
      before any register is written; ids 12 and up behave as before. Verify: a
      host regression covers both edges of the closed range (0, 11 and 12) and
      shows a refused construction leaves the recorded pin activity untouched;
      the on-board check in 5.7 passes.
- [x] 3.2 Remove `machine.UART` from the module and from the build. Verify: on
      the board `machine.UART` raises `AttributeError` while `machine.Pin`
      still resolves, `machine.__dict__` and `machine.__class__` retain normal
      interpreter behavior without adding peripheral API names, and the
      symbol check in 4.1 finds no UART type.
- [x] 3.3 Move the bench plugin `tools/h743bench/actions.py` off the closed
      pins: its power and reset hooks use the `hand` module's names, and its
      README describes the hooks that way. Verify: the script compiles,
      `hand plugin check tools/h743bench/plugin.json` passes, and the hooks
      still work on the bench (5.8).
- [x] 3.4 Record the script-facing change in `docs/hand-module.md`: the closed
      `Pin` range and the removed `UART`, naming the module functions that
      replace them. Verify: the page states both.

## 4. Build gate

- [x] 4.1 From a wiped `build/genhdr`, run the full build per AGENTS.md with
      zero new warnings, and record FLASH and RAM sizes with their deltas.
      Verify: the build exits 0, `nm build/hand-fw.elf` shows the `hand` module
      registered exactly once and no UART type symbol.
- [x] 4.2 Run the host regression suite, `bash tools/test_port.sh`, with the
      new cases from groups 2 and 3 included. Verify: it exits 0.

## 5. On-board verification (requires the board and the H743 bench; must pass before archive)

- [x] 5.1 Boot defaults: after power-on with no script run, every rail's
      `state()` is `False`, all three muxes report `host`, the select pins read
      the strap levels, and the reset line is not driven. Verify: read each
      `state()` in the REPL and measure the pins.
- [x] 5.2 Rails: for each of the seven names, `on()` enables its output and
      `off()` disables it; `5v` also enables the controlled Type-C output;
      `all_off()` leaves every rail off after several were on; `state()` agrees
      throughout. Verify: output LEDs or a meter on each output.
  Accepted: Measured in software for every rail and through the H743 for 3.3 V. The other outputs and the controlled Type-C output were not measured: accepted by the human's ruling of 2026-11-25.

- [x] 5.3 Reset: `reset()` produces a low pulse of at least 1 ms and leaves the
      line high; `reset_hold()` keeps it low across other script work until
      `reset_release()`. Verify: scope or logic analyzer on the reset line.
  Accepted: Timing measured on the board (about 1009 µs low, 200 calls). No scope trace: accepted by the human's ruling of 2026-11-25.

- [x] 5.4 Muxes: `hand.usb_mux.select("host")` and `("external")` switch the
      DUT USB port between the host PC and the internal side (a device on the
      DUT USB socket enumerates on the host, or does not); each UART mux group
      gives SEL1/SEL2 = 1/0 for `host` and 0/1 for `external`, and a logic
      analyzer on both pins shows them always opposite — on the first selection
      after boot and on every change. Verify: recorded traces.
  Accepted: 200 selections read back opposite levels on both groups, including the first after boot. USB enumeration not measured and no logic-analyser trace: accepted by the human's rulings of 2026-11-25.

- [x] 5.5 UART mux function, where the bench has the jumper wires: with group 1
      on `host` and its product-side TX/RX header pins jumpered, bytes sent to
      `serial:0` are echoed back; on `external` they are not. Verify:
      `hand channel attach serial:0`.
- [x] 5.6 Persistence and independence: after `select("external")` on a mux and
      a REPL soft reset, the mux still reports `external`; a script that
      enables a rail after the host has closed its ports completes and enables
      the rail. Verify: `state()` after the reset; the rail output after the
      script finishes.
- [x] 5.7 `machine` on the board: `machine.Pin(1, machine.Pin.OUT)` raises
      `ValueError` and the 3.3 V rail does not change; `machine.Pin(12,
      machine.Pin.IN)` constructs; `machine.UART` raises `AttributeError`.
      Verify: each expression in the REPL, with the rail observed.
- [x] 5.8 Bench plugin: `hand call power_on --device <alias>` powers the H743
      target and `hand call power_off --device <alias>` removes power;
      `hand download --device <alias> --target blank` still completes. Verify:
      the target's power LED and the download's exit status.
  Accepted: `hand call power_on` / `power_off` and `hand download --target blank` passed with the H743's debug port as the power witness. The power LED was not observed: accepted by the human's ruling of 2026-11-25.

## Workflow follow-up

- Run `openspec validate add-hand-board-module --strict` and resolve any
  findings.
- Archive only after every task in group 5 passes on the board.
- Follow-ups outside this change: the SWD/UART select and CDC bridge in this
  repository, the `swd:0` channel in the `hand` repository, and
  plugin-author documentation there.
