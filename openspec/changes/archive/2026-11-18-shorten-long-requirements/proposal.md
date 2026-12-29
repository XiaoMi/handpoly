# Proposal

## Why

`openspec validate --all --strict` exits non-zero at HEAD on four requirement
descriptions longer than the validator's 500-character limit, in
`device-management`, `ipc-protocol` and `product-plugin`. The repository's full
gate cannot pass on a clean checkout, and every change inherits the failure.
Nothing about behavior is wrong; the prose carries path spellings and side
conditions that belong in scenarios or in a requirement of their own.

## What Changes

- Trim `Minimal identity configuration` to its rules and move the directory
  spellings into one new `The identity configuration directory` requirement,
  whose scenario keeps the requirement from being pure prose.
- Trim `` `device setup` publishes the package, then writes the binding `` to the
  order it states, naming the directory and `<HW_ID>.json` without repeating both
  platform spellings.
- Compress `Endpoint location` in one paragraph that keeps every Unix and Windows
  clause the six existing scenarios already pin.
- Trim `The local script is the one the board's configuration names` to the
  resolution rule; the directory spelling stays defined in `device-management`.
- Headers and every existing scenario SHALL stay byte-identical, so no behavior,
  CLI, protocol, error kind or code changes.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `device-management`: two long requirement descriptions are trimmed; the identity
  directory spelling moves into a new requirement.
- `ipc-protocol`: `Endpoint location` is compressed without losing a clause.
- `product-plugin`: `The local script is the one the board's configuration names`
  is trimmed.

## Impact

- `openspec/specs/device-management/spec.md`, `openspec/specs/ipc-protocol/spec.md`
  and `openspec/specs/product-plugin/spec.md` change after archive.
- No code, dependency, protocol or package change.
