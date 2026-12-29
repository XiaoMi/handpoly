# Proposal

## Why

The archived `add-named-download-targets` change left `The download image resolves
against the document and is not read` at 560 validator-measured characters, so
`openspec validate --all --strict` fails on the main `product-plugin` spec. The rule
is right; the prose repeats "exactly as `script` does" and spells out conditions the
same sentence already implies.

## What Changes

- Trim that one description to at most 500 characters, keeping every rule: optional,
  non-empty, not blank, not absolute, resolved against the document, allowed to leave
  it, never required to exist, the same rule for a target, never a package section.
- Keep the header and all scenarios byte-identical.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `product-plugin`: one requirement description is trimmed, with no behavior change.

## Impact

- `openspec/specs/product-plugin/spec.md` changes after archive.
- No code, protocol, CLI, error-kind or package change.
