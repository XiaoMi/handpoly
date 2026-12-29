# Proposal

## Why

Archiving `add-named-download-targets` left one of its modified requirements in the
main `product-plugin` spec at 620 characters, over the validator's 500-character
limit, so `openspec validate --all --strict` fails at HEAD. The text is accurate;
it repeats types and wording that the same paragraph already carries.

## What Changes

- Trim the description of `A download reports eleven fixed members` to at most 500
  characters: keep the member order, the `string`/`null` typing, the lossy UTF-8
  decode, the text-mode equivalent and the no-partial-object rule; drop only
  repeated type words and make the decode clause say `lossily`.
- Keep the header and all five scenarios byte-identical.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `product-plugin`: one requirement description is trimmed, with no behavior change.

## Impact

- `openspec/specs/product-plugin/spec.md` changes after archive.
- No code, protocol, CLI, error-kind or package change.
