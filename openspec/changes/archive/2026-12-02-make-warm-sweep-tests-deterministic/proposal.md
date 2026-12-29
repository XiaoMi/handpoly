# Proposal

## Why

The daemon's call-before-sweep integration case assumes its initial read and call finish before a 200 ms wall-clock timer; a legitimate background warm-up can win that race and fail `a read delivers nothing`, as observed on MR !20. A retry passed without changing code, but restoring a trustworthy test requires explicit ordering rather than a larger timer or weaker assertions.

## What Changes

- Provide explicit, acknowledged warm-sweep steps at the existing injected daemon boundary. Before a requested step, no background warm sweep runs; each step attempts one real sweep, using the same enumeration, cache-fill and warm-enqueue logic as the periodic path.
- Distinguish scan completion from asynchronous board-worker completion. Tests observe queued effects through the existing per-board request queue, not enumeration counters or fixed sleeps.
- Convert only `a_sweep_after_a_call_leaves_the_digest_alone` to explicit scheduling. Preserve its read purity, first-call delivery, single package read, later-sweep and second-call digest assertions, and checked fixture shutdown.
- Keep production periodic timing, request-triggered warming, cold-fill wait budgets and all existing injected entry points unchanged. The addition is an in-process injection API, not a CLI option or IPC control method.
- Add focused scheduling regressions and a concise usage section in `doc/testing.md`. No new dependency, feature, environment override, external runner or CI retry policy.
- Require native Linux and Windows verification; macOS execution is supplementary for this test-assurance change, with identical implementation capabilities on all hosts. Missing required execution blocks completion.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `test-verification`: ordered warm-sweep integration tests use explicit steps, bounded completion waits and unchanged product assertions; step scheduling has the same capabilities on Windows and Unix.

## Impact

- Production-source boundary: `crates/daemon/src/server.rs` (injected scheduling, shared sweep operation and driver lifetime) and `crates/daemon/src/lib.rs` (one additive injected entry-point export). This is not a tests-only diff, but no product behavior change is intended.
- Test boundary: `crates/daemon/tests/common/mod.rs` (fixture setup and bounded step helper) and `crates/daemon/tests/serve_control.rs` (the named case and focused scheduler regressions). Existing callers in `serve_channel.rs` remain compatible and are exercised, not rewritten.
- Documentation: this change's planning artifacts and `doc/testing.md` during implementation. Product requirements in `product-plugin`, process-lifecycle requirements in `integration-test-runtime`, and Rust source-style requirements remain unchanged.
- Out of scope: other CI failures, other periodic workers, wholesale conversion of warming tests, global fake time, changes to `Control`/REPL business logic, CLI/wire/error changes, CI configuration, service-side protection, commit/push/merge/archive and changes to the AGENTS.md MR.
