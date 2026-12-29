# Design

## Context

See proposal.md — Why. The existing contracts and implementation locate each
change at a narrow boundary:

- `device setup` already publishes and compares bytes before rendering
  `SetupResult`; `output::device_setup_to` emits exactly `dut`, `hw_id`, `path`
  and `size`. Its command tests currently expect silence on stderr on success.
- Firmware `chan_carrier.c` reads board carriers at boot. The daemon overlays
  only attached-device carriers and reads board-carrier acceptance/refusal from
  `board.describe`. `lend_refused_carrier` already returns `config-invalid`
  naming the document and firmware reason, but its hint only says to republish.
- `control::DescribeError` already holds the optional wire error kind.
  `DescriptionSource for Control` currently discards that kind before the manager
  renders every failure as a description that is not yet known.
- `stream_configure` validates into locals and applies the assembled coding only
  after member validation, but accepts every nonzero `u32` baud rate. The RP2350
  adapter ignores `uart_set_baudrate`'s return value; the pinned SDK clamps
  requests beyond the UART divisor/clock limits.
- `board_describe` emits the built-in table, then the carrier tail, without a
  merged ordering step. `control-link` already requires word-then-numeric locator
  order; sorting host listings alone would conceal rather than fix this bug.
- The firmware has explicit protocol vector checkers behind CMake `hand-test`,
  with carrier and UART stubs. They are a response-encoding seam, not a firmware
  host test suite or board execution. The ordinary firmware build does not run
  that target.
- Capture history is bounded, stream buffers can drop data, and leases leave
  unobserved intervals. The README's continuous-recording description and
  `--record` help do not clearly distinguish successful recording from complete
  observation.

## Goals / Non-Goals

**Goals:**

- Put guidance where the existing user-facing outcome is rendered, preserving
  stdout payloads and structured failure kinds.
- Reject obviously impossible UART requests before any coding or hardware state
  changes, and verify firmware response order at the emitter.
- Keep host wording shared across Windows and Linux/macOS and report board-only
  verification separately from builds and stand-ins.

**Non-Goals:**

- No new control-link method, channel data format or channel lifecycle.
- No effective-configuration result, rate-precision negotiation or query method.
- No runtime work under the capture-completeness documentation item.

## Decisions

### D1 — Preserve the setup result and add publication/restart guidance on stderr

Keep `SetupResult`, IPC publication and the four stdout fields unchanged. After
confirmed publication, use the existing output path to explain that the package
was written and verified and that adding or changing a board carrier requires a
board restart; publication alone does not establish channel usability. A generic
conditional statement on successful setup avoids carrier-diff tracking or a new
result member. Both output modes receive it on stderr under `cli-conventions`.
A new JSON status or a publish-time channel probe would introduce a second
contract and is unnecessary.

Extend the existing carrier-refusal hint to tell the user to correct the carrier
or resource conflict named by the firmware, publish the corrected package and
restart the board. Preserve the channel and firmware reason in the error, along
with its existing kind and document-dependent placement. Do not turn this into
an automatic retry or alter listing/read behaviour.

### D2 — Preflight the UART hardware limit before committing configuration

Keep the request's validation-and-apply sequence. At the UART hardware boundary,
derive the highest rate the peripheral can produce from its own clock, using the
real peripheral clock and the pinned SDK's own limit, without programming the
UART or using a magic constant. Refuse a request above that bound with the existing
`invalid-params`/`baud_rate` message before calling the stream apply path or
assigning the stream's coding. This preserves
the entire prior configuration, not just its baud field.

A fixed product-level baud ceiling would conflate a valid document's numeric
range with a particular board. Applying first and inspecting the SDK return value
would already change hardware on a rejected request. Neither is appropriate.
This change does not require exact agreement between a requested rate and its
rounded hardware rate; preserve existing representable-rate behaviour. The REPL
stream remains governed by its existing non-configurable behaviour.

The stream vector checker can verify a rejected request, unchanged applied coding
and no apply call through its existing stubs. The actual clock/divisor boundary
and continued traffic at the prior settings still need a board run.

### D3 — Use the existing description error kind before reducing it to text

In the existing `Control` description-source adapter, use
`DescribeError.kind` to distinguish `unsupported-method` and render the
firmware-upgrade guidance before returning the existing textual detail to the
manager. Give timeout and other non-description failures the connection/board
state guidance. Retain useful original error detail and the timeout budget.
Keep `channel-attribution-ambiguous`, existing waits, failed-exchange caching
rules and no-port-open failure behaviour. Matching human-readable substrings
would confuse an unrelated error containing the same words with a wire kind;
introducing a new public failure type is unnecessary.

Exercise the real `Control` adapter as well as the manager's existing description
cases, so a fake source cannot make a test pass while the wire kind is lost in
production. No failure is converted into a board model or a fallback binding.

### D4 — Order only the merged response view

Form a bounded view of built-in and carrier declarations for each
`board.describe` response and emit that view in locator order. Compare the word
portion as bytes and the numeric suffix as a number, not the complete locator
string. Reuse the existing tables and bounds; leave allocation order, stream
numbers, buffer indexes, pin reservations and carrier refusals unchanged.
Reordering backing tables risks changing stream identities, and sorting the two
sources independently then concatenating them still violates the contract.

The ordering is fixed in the firmware; no ordering checker is added. The emitted
order is verified on a board and stays unverified without one.

### D5 — Capture limits are prose, not a runtime feature

In both READMEs' capture/recording sections and shared CLI help for retained reads,
attachment and `--record`, state all three facts: capture is best-effort, data may
be lost, and recording success does not imply complete data. Update the existing
user manual consistently where it describes setup/carriers or recording.
For capture, only documentation/help text and focused wording assertions change;
no notice is emitted into raw stdout or a record file, and no capture state,
recording implementation or result shape changes.

## Risks / Trade-offs

- [Success guidance breaks tests that require empty stderr] → update the owning
  setup command assertions, retaining the exact stdout object, success exit and
  publish/read-back assertions.
- [A refused carrier is mistaken for a failed publish] → keep confirmed packages
  in place and explain recovery through the existing later refusal error.
- [Hardware programming happens before rejection] → preflight before every apply
  or coding assignment; a rejected request carrying other changed fields must
  leave them all unchanged.
- [Stubbed hardware checks are overstated] → report CMake compilation, explicit
  vector-check execution and real board verification separately. Missing board
  verification stays unverified.
- [Platform-specific help loses the capture warning] → use common help wording
  and run the host gates natively on each available platform; unavailable native
  platforms remain unverified.

## Migration Plan

Ship the host wording and firmware fixes together with their existing wire
shapes. A caller that previously asked a control UART for an obviously impossible
rate now receives `invalid-params`; correcting the requested rate is the recovery.
After publishing a package that adds or changes a board carrier, restart the
board and use the existing description/refusal path. Rollback is a coordinated
source revert, not a new compatibility mode. No package or capture-data migration
is required, and this planning/implementation run does not archive the change.
