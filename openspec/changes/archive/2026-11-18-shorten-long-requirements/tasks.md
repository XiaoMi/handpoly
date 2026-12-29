# Tasks

## 1. Trim the four long requirements

- [x] 1.1 Rewrite the four descriptions in the delta so each is at most 500 characters, move the identity directory spelling into the new `The identity configuration directory` requirement, and keep every existing scenario byte-identical. Verify: a Python comparison of each requirement's scenario block between `openspec/specs/<capability>/spec.md` and the delta prints `True` for all four, and each new description is ≤500 characters.

- [x] 1.2 Confirm the delta is well formed and every header still matches the main spec. Verify: `openspec validate shorten-long-requirements --strict` exits 0.

## 2. Land it and re-open the repository gate

- [x] 2.1 Archive this change so the main specs carry the trims, then confirm the repository-wide gate is green and the specs moved only in prose. Verify: `openspec validate --all --strict` exits 0, and `git diff openspec/specs` shows description changes only, with every `#### Scenario:` line unchanged.

## Workflow follow-up

- This change must be archived before `add-named-download-targets` runs its Gate 2, because that change's task 5.1 requires `openspec validate --all --strict` to pass and cannot own these spec edits.
