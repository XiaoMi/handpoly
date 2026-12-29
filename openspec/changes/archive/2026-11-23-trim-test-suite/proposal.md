# Proposal

## Why

The workspace carries 1019 `#[test]`/`#[tokio::test]` functions against 691 specification scenarios. Much of that count is single-assertion parameter variants and the same scenario asserted twice, once at unit level and again end to end. Every required native verification run pays for all of them, and a failure names a test whose distinct case is hard to connect back to the scenario that justifies it.

The suite is now the limiting cost of the required Windows/Linux gates. Reducing it to fewer than 500 cases, without dropping a scenario or a business assertion, keeps the verification contract in `test-verification` and `integration-test-runtime` intact while making each run and each failure cheaper to read.

## What Changes

- Reduce the workspace to fewer than 500 test functions, counted as `#[test]` and `#[tokio::test]` functions under `crates/`, with a planning target of 464.
- Merge same-fixture parameter families into one table-driven test that keeps every original assertion.
- Remove a test only when another test asserts the same specification scenario, preferring the layer closer to the protocol or the user; the removed test is recorded with the test that replaces it.
- Keep the in-flight `cover-download-on-windows` scope untouched: `crates/hand/tests/download.rs` (45 cases) and `crates/test-support/` (18 cases) are read as fixed inputs, never edited.
- Do not change production code, wire protocol, CLI shape, error kinds, fixtures or specifications. **Not BREAKING**: no product surface changes, and no scenario loses coverage.

Planning targets by area (workspace total ≤ 500):

| Area | Current | Target |
| --- | --- | --- |
| `daemon` unit | 386 | 137 |
| `daemon` integration | 145 | 77 |
| `hand` unit | 66 | 32 |
| `hand` integration excluding `download.rs` | 197 | 86 |
| `hand` `tests/download.rs` | 45 | 45 (untouched) |
| `control-link` unit + vectors | 120 | 45 |
| `contracts` | 42 | 24 |
| `hand-test-support` | 18 | 18 (untouched) |
| Total | 1019 | 464 |

Final landing: 469, with the three per-file deviations recorded in design D6 (`device_list` 2, `cli_shape` 5, `channel_attach_raw` 7). The 500-case ceiling is met.

## Capabilities

### New Capabilities

None. Test-suite composition is not a product behavior.

### Modified Capabilities

None. Every `openspec/specs/*` requirement and scenario keeps at least one covering test; no requirement text changes. `skip_specs: true` records that this is a test-only structural refactor.

## Impact

About forty test modules under `crates/*/src/**` and `crates/*/tests/**`, plus their shared harness helpers where a merged test needs a small extraction. `doc/testing.md`, `crates/hand/tests/download.rs` and `crates/test-support/` are not edited because `cover-download-on-windows` already owns them; the suite inventory is recorded in this change until that change archives.

Verification stays the ordinary native Cargo commands. The reduction is accepted only when the four workspace gates pass on native Windows and Linux, the counted total is at most 500, and the scenario-to-test cross-check shows no orphaned scenario.
