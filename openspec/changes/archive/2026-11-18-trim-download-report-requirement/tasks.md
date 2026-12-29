# Tasks

## 1. Trim the one long description

- [x] 1.1 Replace the description in the delta with the trimmed text, keeping the header and every scenario byte-identical. Verify: the description is at most 500 characters and a comparison of the scenario block against `openspec/specs/product-plugin/spec.md` prints `True`.

- [x] 1.2 Validate the change. Verify: `openspec validate trim-download-report-requirement --strict` exits 0.

## 2. Land it

- [x] 2.1 Archive this change and confirm the repository gate. Verify: `openspec validate --all --strict` exits 0 and `git diff openspec/specs/product-plugin/spec.md` shows only that one description changed.

## Workflow follow-up

- Archive before any further change runs `openspec validate --all --strict`.
