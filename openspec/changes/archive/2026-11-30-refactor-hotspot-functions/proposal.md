# Proposal

## Why

The workspace's static complexity report identifies five concentrated hotspots, while their explanatory comments duplicate or obscure the specification contracts. Refactor these hotspots without changing functionality, and establish the requested source style: explanations in OpenSpec, no explanatory code comments, and only indispensable, concise public rustdoc.

## What Changes

- Keep the five targets fixed by cyclomatic complexity, not by coverage-adjusted CRAP ranking: `dispatch` (60), fixture `run` (53), `ChannelManager::lend` (51), `handle_connection` (44), and `decode_value` (32).
- Reduce dispatch boilerplate, separate fixture modes, extract the lease transaction's existing phases, and separate ordinary connection service from attachment service. Keep CBOR's readable type match; its change is limited to repeated decode-error conversion and comment cleanup, with no promised CC reduction.
- Preserve all external results, error details and precedence, protocol bytes, mode arguments and observations, side-effect ordering, lock/await boundaries, cancellation behavior, and checked cleanup.
- Remove explanatory comments from the five target functions and helpers directly extracted or changed for them. Minimize rustdoc in that same scope; retain public contracts only when the signature is insufficient. Capture valid missing explanations in the owning OpenSpec capability or this change's design; do not preserve stale implementation claims as requirements.
- Update only the repository-root `AGENTS.md` comment/rustdoc section during implementation. The policy applies to future edits; this change does not clean every existing comment in the repository.
- Clarify existing IPC concurrent-client behavior with cancellation-safe framing scenarios. This documents behavior already supported by the serve-loop regressions; it introduces no wire or runtime behavior change.
- Verify structural improvements and same-host coverage-adjusted CRAP against the existing `crap-baseline.json`, including extracted helpers. Do not rewrite the baseline, change analysis thresholds, exclude fixtures, or add a CI gate to make the report pass.

## Capabilities

### New Capabilities

- `rust-source-style`: Establishes the repository's minimal rustdoc and specification-owned explanation policy, including the boundary between new/touched code and deferred repository-wide cleanup.

### Modified Capabilities

- `ipc-protocol`: Clarifies the existing concurrent-client contract: cancelling a pending read preserves framing state and does not manufacture peer closure, and pipelined requests remain usable across slow dispatch. The existing request methods and outcomes are unchanged.

## Impact

- Production source: targeted functions and their directly related helpers in `crates/daemon/src/server.rs`, `crates/daemon/src/channel/manager.rs`, and `crates/control-link/src/cbor.rs`.
- Dev-only source: `crates/test-support/src/fixtures/process_fixture.rs`; keep the thin fixture entrypoint, direct-rustc build, source-freshness check, and product dependency exclusion unchanged.
- Tests: focused existing daemon serve/channel/control/device/lease suites, manager tests, CBOR tests, fixture tests, and lifecycle/download callers. Preserve their business assertions and explicit teardown; add only specific missing regression assertions.
- Guidance: root `AGENTS.md`; no edits to global agent guidance, OpenSpec configuration, archived changes, dependency manifests, transport implementations, or unrelated `warm_bench`/`warm_sweep` code.
- Required native verification: Linux. Native Windows verification is explicitly deferred by human ruling for this change (temporary) and remains not verified; cross-target compilation is supplemental only.
- The active `cover-download-on-windows` change is independent and must not be edited or absorbed.
- No new dependencies, public API changes, feature additions, protocol version changes, commit/push/merge/archive action, or repository-wide cleanup.
