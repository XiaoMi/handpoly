# Tasks

## 1. Trim the description

- [x] 1.1 Replace the description with the trimmed text and keep every scenario. Verify: the description measures at most 500 characters and the scenario block is byte-identical to the main spec's.

- [x] 1.2 Validate the change. Verify: `openspec validate trim-download-image-requirement --strict` exits 0.

## 2. Land it

- [x] 2.1 Archive and confirm the repository gate. Verify: `openspec validate --all --strict` exits 0 and `git diff openspec/specs/product-plugin/spec.md` shows only this description.
