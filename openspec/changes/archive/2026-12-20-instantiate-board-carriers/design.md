# Design

## Context

See proposal.md — Why, and the two changes this one builds on:
`rebuild-channel-model` (the declaration, the channel table) and
`carry-channels-on-control-link` (the `control` endpoint, the per-stream buffer,
the per-channel UART pump). The current state that shapes the approach:

- The firmware never parses the package: `plugin_package` is host-only and the
  manifest section is the raw `plugin.json`. The firmware has QCBor but no JSON
  parser, and no RAM budget for one.
- The firmware reads the published package's script section through the
  structural reader (`inspect`'s rules) when the daemon falls back to the board
  copy; `hand_store_boot()` runs before the io task starts.
- A package reader ignores a section type above the ones it knows, which is what
  lets a type-`3` section coexist with a reader that has not heard of it.
- Both boards have two PL011s; UART0 is the DUT channel's. `pico2` currently
  declares a build-time control-endpoint UART on UART1 (`uart:0`, GPIO4/5) so
  that the stream path could be measured; its pins sit in `reserved_pins`.
- The daemon's overlay (`attribution::overlay`) merges the cached manifest's
  `carriers` over the description and recomputes it per binding attempt; a
  document-dependent command fails `config-invalid` naming the document when the
  document is at fault.
- On `hand_rp2354b`, GPIO0–6 are rails; on `pico2`, GPIO16/17 are the DUT debug
  pads and 30 GPIO exist in total.

## Goals / Non-Goals

**Goals:**

- A `board` carrier the firmware applies at boot from its own copy of the
  package, with no JSON parsing, a refusal the host can show, and nothing
  applied while the board runs.
- The package's channel section derived from the manifest alone, so `device
  dump` keeps reproducing the published bytes.
- Refusals surfaced where they are actionable and nowhere else.

**Non-Goals:**

- A carrier applied at publish time, or retracted while the board runs.
- An I2C/SPI peripheral, a PIO UART, more than one instantiable UART instance, or
  any change to the USB descriptor.
- Pin arbitration between a carrier and `machine.Pin` beyond the existing
  `reserved_pins` mechanism.
- A protocol bump: version `1` has not shipped.

## Decisions

### D1 — A type-`3` package section carries `board` carriers in CBOR

The host derives the section from the manifest deterministically (document order,
key order `channel`, `peripheral`, then pins in role order, shortest-form
integers) and the firmware reads it with the QCBor decoder it already has. The
alternatives: a JSON parser in firmware (RAM, a new dependency, a second grammar
to keep in sync with the host's validator) or the host pushing carriers over the
control link after `fs.put` (a second source of truth that survives a republish
by being stuck in flash state). A section in the package is read at boot exactly
as the daemon reads the manifest, and `device dump` reproduces it because the
builder is a pure function of the document. The section carries no transport:
both ends derive it from the peripheral type through one table each.

### D2 — Carriers apply at boot only; refusals ride in `board.describe`

The firmware reads the channel section once after `hand_store_boot()` and before
the io task starts, appends applied entries to a run-time tail of the channel
table, and records refusals with a reason string. Applying at publish time would
need a control method, a "quiesce the peripheral" handshake and a way to retract
a channel mid-session; boot-time application needs none, and matches how the
manifest itself takes effect for the daemon (the next binding attempt after a
boot). The cost — `device setup` followed by a reset — is stated in the manual.

### D3 — A carrier names a peripheral type; the firmware allocates the instance

`peripheral: uart` names a type, never `uart1`. A document naming an instance
would push a board's instance map into a product document, and the pins are
already board-specific enough. The firmware allocates the first PL011 no
build-time channel uses — UART1 on both boards — and refuses a carrier when none
is free. On RP2350 any GPIO can serve either PL011 through `GPIO_FUNC_UART`, so
the pins do not constrain the choice.

### D4 — A refusal is validated at the trust boundary and surfaced only where it bites

The section in flash is input the firmware did not write, so every map is checked
as the host would have checked it: peripheral type, pin existence, pin
reservation (rails, muxes, the debug lines, earlier carriers, the DUT UART's
pins), instance availability. A malformed section refuses every carrier rather
than applying a prefix of it. The daemon surfaces `refused` only to commands that
need the document (`download`, a lease), never to `ls` or `read`, so a refused
carrier cannot make a board's working channels look broken.

### D5 — Settings for a `board` carrier's channel are judged at load

Because a `board` carrier states its peripheral, the host knows the channel's
transport before any board is attached, and judges the document's entry for it at
load with the same member table the bind uses. This keeps `hand plugin check`
off-line-complete for carriers; an `attached` carrier states no transport and is
judged at bind, as before.

### D6 — The `pico2` build-time control channel gives way to the carrier

`carry-channels-on-control-link` declared `uart:0` on UART1 so the stream path
could be measured. With this change a carrier declares the same lines on any free
locator, and the build-time entry would consume the one instance a carrier can
use, so the entry and its two reserved pins are removed.

## Risks / Trade-offs

- [`device setup` no longer takes effect without a reset for `board` carriers] →
  the manual says so; `attached` carriers keep the publish-takes-effect rule
  because the daemon merges them.
- [The firmware reads a package section it did not write] → the section's
  encoding is pinned by the `plugin.pkg` vector and checked by `generate.py
  --check`; a malformed section is ignored with every carrier refused, never
  applied partially.
- [A product names pins that exist on one board and are rails on another] → the
  board refuses the carrier with a reason naming the pin and its reservation;
  the product's `download` to that channel then fails `config-invalid` naming the
  board's reason.
- [Only one UART can be instantiated] → a second `uart` carrier is refused for
  want of a free instance; a PIO UART, if ever added, widens the allocation and
  nothing else.

## Migration Plan

Daemon and firmware ship together under protocol `1`. Documents written for the
old `carriers` shape (`kind: usb`) fail validation as `config-invalid` naming
the entry; the fix is to rename `kind` to `device: attached`. Rollback is a
revert of both halves plus a regeneration of the two fixture vectors.

## Shortcuts

- [The zero bytes between two package sections are not verified] → a table
  longer than `HAND_CARRIER_MAX_ENTRIES` holds no section this boot can locate;
  a channel section longer than `HAND_CARRIER_SECTION_MAX` (one store block) is
  read to its bound and decoded, so the carriers the bound holds are refused by
  name while the ones past it go unnamed. The daemon verifies the padding of
  every package it publishes and the board's store only receives packages that
  path built. Upgrade when packages can reach the store that no daemon built,
  or when a bench carries more carriers or a longer section than the bounds
  hold.
