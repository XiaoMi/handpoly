# Proposal

## Why

The archived version-0 contract still carries what the board cannot honestly report — a
reset cause the MCU cannot always attribute, a bare second-core counter, and an uptime
that wraps at 2^32 — plus a `diag` event that adds a third envelope shape and an event
name to a protocol that never sends either. Only the canonical fixtures pin this contract
today, so tightening it now costs one delta instead of a protocol version bump later.

## What Changes

- The `ping` result carries `uptime` instead of `uptime_ms`: milliseconds since reset as
  an unsigned 64-bit integer that does not wrap, so a value of 2^32 or more is an 8-byte
  integer. **BREAKING** for anything already encoding `uptime_ms`.
- The `reset` member and its six-value enumeration are gone, together with the scenario
  for a cause that cannot be attributed.
- The `core1_hb` integer is replaced by `mp_runtime`, a map whose only version-0 member is
  `heartbeat`, a 32-bit counter of the second core that wraps at 2^32. Being a map lets a
  later member — the second core's run state, for example — join without a version
  change, through the existing rule that an unknown key is ignored.
- The `diag` event is gone: its `Diag event data` requirement, the scenario that framed
  diagnostic text, the event envelope shape, the sentence and scenario that let events
  interleave with responses, and every statement that treats `diag` as an event name. A
  request whose method is `diag` is an unknown method and fails as `unsupported-method`.
  **BREAKING** for any host that tolerated an event.
- Version 0 defines one method and no event: the board sends no unsolicited message.
- A new rule states that a `ping` request's `params`, when it is a map — unknown keys
  included — means no arguments, and that only a `params` which is not a map fails as
  `invalid-params` with the message `params: expected a map`.
- The canonical vectors are re-pinned: `pong.res.bin` carries the new members, `diag.ev.bin`
  is deleted, and the README's byte tables, vector list and digests are recomputed.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `control-link`: the version-0 envelope, method set, `ping` result members, the `ping`
  `params` rule, and the canonical fixtures.

## Impact

- `openspec/fixtures/control-link/generate.py` and `README.md` are rewritten, `pong.res.bin`
  is re-generated, and `diag.ev.bin` is deleted; `ping.req.bin`, `error.res.bin` and
  `invalid-indefinite.bin` keep their bytes.
- No Rust changes: no crate reads these fields yet.
- `hand-fw` is untouched here; it implements the protocol by reading
  `openspec/specs/control-link/spec.md` and `openspec/fixtures/control-link/` in place, so
  it sees the tightened contract with nothing to re-sync.
- `doc/design.md` names the two authoritative paths but no field or event, so it stays as
  it is.
