# Proposal

## Why

The board control-link wire protocol — the only machine channel between this
repository's daemon and the board firmware — currently has no owner here: two
documents point at `hand-fw` for the definition, and a cross-repository reference
is a broken link inside OpenSpec, so neither side can be reviewed against a
contract. The host side also has nothing to test against: no shared byte vectors
exist, so both ends could drift while both suites stay green.

## What Changes

- Add a new capability model, `control-link`, that specifies the wire protocol
  this repository owns and the firmware implements: frame framing, the CBOR
  subset, the request/response/event envelope, the v0 method set (`ping`
  request/response and `diag` events), the three error kinds, the version-string
  convention, and the canonical fixtures that pin bytes for both ends.
- Add `openspec/fixtures/control-link/` with five `.bin` byte vectors
  (`ping.req`, `pong.res`, `diag.ev`, `error.res`, and the negative
  `invalid-indefinite`), a `generate.py` that reproduces them from pinned values
  (`--check` compares the tree and prints digests), and a `README.md` that
  explains every frame byte by byte and states the provenance of the vectors.
- Correct the two documents that hand protocol ownership to the firmware
  repository: `doc/requirements.md` §7 and the header sentence of
  `doc/design.md`. Both will say the protocol and its fixtures are owned by
  `hand` and that `hand-fw` implements it while reading this repository's
  definitions and fixtures directly; `hand-fw` keeps no copy of either.

Out of scope for this change: no Rust code, no daemon board-link client, no
`device list` `path` change, no `hand board ping` command, and no change inside
`hand-fw`. Those follow once the contract is reviewed.

## Capabilities

### New Capabilities

- `control-link`: the board control-link wire protocol — framing, encoding subset,
  envelope, v0 methods, error kinds, oversized-value policy, firmware version
  string, canonical fixtures, and who owns the definition.

### Modified Capabilities

None. No existing capability's requirements change: this adds a contract nothing
in the repository implements yet.

## Impact

- `openspec/specs/control-link/spec.md` — the new truth source.
- `openspec/fixtures/control-link/` — new canonical vectors, generator and README.
- `doc/requirements.md` §7 and `doc/design.md` header — ownership statements.
- `hand-fw` is not edited here; its parallel change reads this repository's spec
  and fixtures in place and keeps no snapshot.
- No dependency, crate, CLI surface or daemon behaviour changes in this change.
