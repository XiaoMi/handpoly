# The `hand` module

`hand` is the board's plugin-facing interface: named power rails, the debug
header's function and the board's signal muxes. A product plugin — the script
`hand` publishes to the board — names a function instead of a GPIO, so board
pin numbers, polarities and the safe select combinations stay in the firmware.

```python
import hand
```

Besides `__name__`, the module's own API is exactly `board`, `power`, `mux` and
`debug`: there is no other board function to import or call. Any other board or
peripheral name — `hand.adc`, `hand.led` and the like — raises
`AttributeError`. Interpreter-provided attributes such as `__dict__` and
`__class__` are not part of this API and keep their normal behaviour.

The authority for the behaviour is the `micropython-hand` spec
(`../../openspec/specs/micropython-hand/spec.md`, synced from the archived
`2026-11-26-add-hand-board-module` change), and the debug-line function and the
DUT serial port are specified by the `swd-uart-mode` and `dut-uart-bridge`
specs (`../../openspec/specs/swd-uart-mode/spec.md` and
`../../openspec/specs/dut-uart-bridge/spec.md`). This page is the explanation for
plugin authors, not a second specification: where the two differ, the spec
wins.

The channels a board declares over the control link (`board.describe`) all come
from one table in the firmware — `hand_channels[]` in the board's
`board_ctrl.c` — which the description is encoded by walking, so a board states
its channels and their interfaces in that one place and nowhere else; the one
addition is a package's `board` carriers, which the firmware applies at boot —
it reads the published package's channel section once, appends one channel per
carrier it can apply to that table for the life of the boot, reports the
carriers it refused beside the build-time ones, and the pins an applied
carrier takes leave the `machine.Pin` pool for that boot. A channel
may also be carried on the control link itself: a `control` endpoint names one
stream of the link, and that channel drives the uart its entry names with no
USB interface of its own (`swd-uart-mode` names the DUT serial channel's own
lines; they are unaffected).

## `hand.board`

`hand.board` is a read-only string naming the compiled target board — one of
the repository's target boards, `"hand_rp2354b"` or `"pico2"`:

```python
hand.board                       # 'hand_rp2354b', or 'pico2' on a Pico 2 build
```

A plugin can check it before touching anything else: the resource names below
are the board's declared ones, so a script published to a different board asks
that board for its names via `hand.power.names()` and `hand.mux.names()`
instead of assuming the `hand_rp2354b` inventory.

## The `pico2` board

On a `pico2` build — `hand.board == "pico2"`, a Raspberry Pi Pico 2 — the board
declares no rails and no muxes, so the resource namespaces are empty:

- `hand.power.names()` returns `()` and every `hand.power.rail(name)` raises
  `ValueError`, switching nothing; `hand.power.all_off()` returns normally,
  having switched nothing.
- `hand.mux.names()` returns `()` and every `hand.mux(name)` raises
  `ValueError`, changing nothing.
- The debug-function select is the board's only switch: `hand.debug` and the
  DUT serial port behave exactly as described above, on the same pads
  GPIO16 (SWCLK / DUT TX) and GPIO17 (SWDIO / DUT RX). There is no
  script-facing rail to power the DUT with; power it externally before
  selecting `uart`.
- `machine.Pin` accepts the whitelisted pads GPIO0–15, GPIO18–22 and
  GPIO26–28. GPIO16/17 (the DUT debug-header pads), GPIO23 (the SMPS
  power-save select wired to the onboard regulator, not brought out to the
  header), GPIO24 (VBUS sense), GPIO25 (the onboard LED) and GPIO29 (the VSYS
  monitor on ADC3) are reserved
  by the board, and ids of 30 and up name no pad on this board.

Everything else — the module surface, the boot defaults, the soft-reset
behaviour and the `fs.*` file store — is the same as on `hand_rp2354b`.

## `hand.power`

`hand.power.names()` returns the rail names the board declares, in descriptor
order — on this board:

```python
hand.power.names()               # ('1v8', '3v3', '5v', '12v', 'dc1', 'dc2', 'dc3')
```

Seven rails, each a switch. A switch has exactly three methods: `on()`, `off()`
and `state()`.

| rail | GPIO | net | `on()` |
|---|---|---|---|
| `"1v8"` | 0 | SW1V8 | 1.8 V output enabled |
| `"3v3"` | 1 | SW3V3 | 3.3 V output enabled |
| `"5v"` | 2 | SW5V | 5 V output **and** the controlled Type-C output enabled |
| `"12v"` | 3 | SW12V | 12 V output enabled |
| `"dc1"` | 4 | SWDC1 | DC pass-through channel 1 enabled |
| `"dc2"` | 5 | SWDC2 | DC pass-through channel 2 enabled |
| `"dc3"` | 6 | SWDC3 | DC pass-through channel 3 enabled |

`5v` is one switch for two connectors: the 5 V output and the controlled Type-C
power output share the SW5V enable, so `hand.power.rail("5v").on()` enables
both and `off()` disables both.

```python
hand.power.rail("3v3").on()      # 3.3 V on, before the call returns
hand.power.rail("3v3").state()   # True
hand.power.rail("3v3").off()
hand.power.rail("3v3").state()   # False
```

`state()` reports the switch, not a measurement: it says whether the enable is
on, never whether a voltage is present at the connector. It answers from the
board's own record of what the script selected, starting from the hardware
default.

```python
hand.power.all_off()             # every rail's switch off, before returning
```

`hand.power.rail(name)` takes exactly the seven names above:

- an unknown name, such as `"3v"`, raises `ValueError` and switches nothing;
- a non-string argument, such as `3`, raises `ValueError` and switches nothing;
- a rail name is accepted and `on()`/`off()` take effect before they return.

## `hand.debug`

The DUT debug header — SWCLK, SWDIO and nRESET. `debug` exposes exactly two
methods, `select` and `state`, for what SWCLK/SWDIO carry. The module never
drives nRESET_OUT: resetting the DUT is the debug host's job, done through the
debug protocol or by cycling a power rail.

### SWCLK/SWDIO: `swd` or `uart`

The two other debug lines carry one function at a time:

```python
hand.debug.state()             # 'swd' after boot, or 'uart' after a selection
hand.debug.select("uart")      # lend SWCLK/SWDIO to the DUT serial port
hand.debug.select("swd")       # take them back for the SWD probe
```

- The boot default is `swd`. **Only a script or a board reset changes the
  function**: a USB re-enumeration, a MicroPython soft reset, and the host
  opening or closing the serial port leave it as it is. A board reset always
  restores `swd`.
- `select(state)` returns only once the function is in effect; the next
  `state()` already reports it. Selecting the function already in effect
  changes nothing on the lines, but it is still a request: an open SWD session
  or a missing answer makes it raise like any other selection.
- While `uart` is selected, a DAP host's `DAP_Connect` is answered "disabled"
  and touches neither line; `DAP_Info` and `DAP_HostStatus` still answer.
  Switching back to `swd` lets the host connect again.
- `hand.debug.state()` is a read-only query: calling it never disturbs an open
  SWD session or the serial port.

`select` can fail three ways:

| error | when | what to do |
|---|---|---|
| `ValueError` | the name is not exactly `"swd"` or `"uart"` (including a non-string argument) | pass one of the two names; nothing was changed |
| `OSError` with `EBUSY` | an SWD host holds the connection open | stop the debug session in that host, then select again; nothing was changed |
| `OSError` with `ETIMEDOUT` | core 0 did not answer within 1 second | the request was **not** withdrawn: it may still be served. Ask `hand.debug.state()` after a moment; never assume it failed |

A Ctrl-C during the wait interrupts the script, not core 0's work: the request
may still take effect afterwards, and `state()` is the answer.

> **Power the DUT before switching.** With the DUT unpowered, the serial
> transmit line idles high and that level can feed the DUT through its input
> protection. Power the connected DUT first (for example
> `hand.power.rail("3v3").on()`), then `select("uart")`.

## The DUT serial port

While the function is `uart`, SWCLK/SWDIO are one ordinary serial port: GPIO16,
the DUT transmit line (the header's SWCLK wire), carries the bytes the host
writes to the DUT serial interface in the order sent, and GPIO17, the DUT
receive line (SWDIO), carries the bytes received from the DUT, delivered to
the host in the order received. The host opens the third CDC interface — named
`UART`, interfaces 6 and 7 of the composite device — as a normal serial port;
the operating system's serial driver binds it without a vendor driver.

- **Byte path.** The firmware does not alter the bytes in either direction, and
  the receive line is pulled up so an unconnected input reads idle.
- **Line coding comes from the host.** Until the host configures the port it runs
  at 115200 bit/s, 8 data bits, no parity, 1 stop bit. Accepted: 5 to 8 data
  bits, 1 or 2 stop bits, and no, odd or even parity. A value the UART cannot
  produce — bit rate 0, 1.5 stop bits, mark or space parity — leaves the
  previous coding in effect.
- **No firmware bit-rate ceiling.** A rate the UART cannot generate runs at the
  highest it can, and the host is not told.
- **Limits, accepted up front.** Transfer is polled: there is no flow control and
  no drop counter, and bytes that arrive while the bridge or the host cannot take
  them are lost (for example while the host has not opened the port, or while the
  io task is busy with a flash write). 115200 bit/s is the design's comfortable
  rate; the sustainable rate of a continuous stream is whatever the bench
  measures, not a figure this page states. The REPL, the control link and the
  DAP channel keep being served while the port is in use.
- **While the function is `swd`** the `UART` interface still enumerates, but
  writes are discarded and reads return nothing: switching to `uart` is what
  connects the port to the lines.

## `hand.mux`

`hand.mux` is the one uniform, name-addressed interface for every signal mux
the board declares. `hand.mux.names()` lists the mux names in descriptor order
— `('uart1', 'uart2', 'usb')` on this board — and `hand.mux(name)` returns that
mux's switch object, which has exactly three methods: `select(state)`,
`state()` and `states()`.

```python
hand.mux.names()                     # ('uart1', 'uart2', 'usb')
hand.mux("uart1").select("host")     # UART mux group 1 to the host serial port
hand.mux("uart2").select("external") # group 2 to its product-internal serial lines
hand.mux("usb").select("host")       # DUT USB port to the host PC
hand.mux("usb").state()              # 'host'
hand.mux("uart1").states()           # ('host', 'external')
```

### `uart1` and `uart2`: the two UART mux groups

Each group has two select pins, and the states are:

| selection | SEL1 | SEL2 | connects the group's product-side lines to |
|---|---|---|---|
| `"host"` | high | low | the host serial port |
| `"external"` | low | high | the group's product-internal serial lines |

The two select pins are always at opposite levels — on the first selection after
boot as on every later one. A group is written as one pair: both levels go out
in one register write and both output enables in the next, so the pair reaches
the wires together and never sits at an intermediate level, even for the length
of one write. The two states the hardware could otherwise reach are therefore
unreachable: both low isolates the group, and both high shorts the host serial
port to the product-internal MCU.

### `usb`: the DUT USB mux

The DUT USB port, between the host PC and the product-internal counterpart:

| selection | USB_MUX_SEL (GPIO7) | DUT USB port sees |
|---|---|---|
| `"host"` | low | the host PC |
| `"external"` | high | the product-internal counterpart |

`hand.mux(name)`:

- takes exactly the names `hand.mux.names()` lists; any other name, string or
  not, raises `ValueError` and changes nothing;
- `select(state)` takes exactly the names `states()` lists; anything else,
  string or not, raises `ValueError` and leaves the pins where they were;
- `state()` reports the board's record of the mux, starting from the hardware
  default.

## Boot defaults, soft reset, and the host

- **Nothing is driven at boot.** Every rail is off, and every mux sits on its
  hardware default (`host` for `uart1`, `uart2` and `usb` on this board — their
  strap levels). The debug lines carry `swd`. No module code runs at boot;
  `state()` simply answers these defaults until the script acts.
- **A soft reset changes nothing.** The module's state lives in C, outside the
  Python heap, and nothing in it is rebuilt by a soft reset. A rail left on stays
  on, a mux left on `external` stays there, and the debug lines stay as they
  were lent. `state()` reports it. Only a board reset puts everything back, the
  debug lines included.
- **Every call acts on the board and returns.** No call waits for the host or for
  either USB link; a script that runs after the host has closed its ports still
  switches rails and muxes.

## What this changed for scripts

Board pin numbers are no longer the script-facing interface, and two pieces of
`machine` are gone:

- **`machine.Pin` accepts exactly the whitelisted pads of the compiled target
  board**, the pads no board function owns: GPIO12–15 and GPIO20–47 on
  `hand_rp2354b`; GPIO0–15, GPIO18–22 and GPIO26–28 on `pico2` (board note
  above). Any other id raises
  `ValueError` naming the id before any register is written, and the message
  distinguishes two cases. Pads a board function owns are reported as
  "reserved by the board"; drive them through the owning namespace. On
  `hand_rp2354b` GPIO0–11, the power and mux control nets, belong to
  `hand.power` and `hand.mux` — a rail is `hand.power.rail("3v3").on()`, a mux
  is `hand.mux("uart1").select("host")` — and GPIO16–19, the DUT debug-header
  nets SWCLK, SWDIO, SWO and nRESET_OUT, belong to `hand.debug`; SWO and
  nRESET_OUT have no script-facing API at all. On `pico2` the reserved pads
  are GPIO16/17, the DUT debug pads behind `hand.debug`, and the onboard nets
  GPIO23/24/25/29, which have no script-facing namespace. An id outside the
  whitelist that is not a pad at all — negative, or 48 and up on
  `hand_rp2354b`, 30 and up on `pico2` — names no pad on this board and is
  reported as "not a GPIO on
  this board". The refusal looks at the id exactly as written, so an
  out-of-whitelist id refuses instead of being cut to its low eight bits and
  reaching some other pad's register.
- **`machine.UART` is removed.** Constructing one bound UART0 to GPIO0/1 and
  UART1 to GPIO4/5, which are the `1v8` rail enable and the `dc1` pass-through
  enable: the idle TX level would have switched a power rail, so the type is
  gone and `machine.UART` raises `AttributeError`. `machine` still exposes
  `mem8`, `mem16`, `mem32` and `Pin`. A script-driven UART with explicit pins can
  come back later if a plugin needs one.
