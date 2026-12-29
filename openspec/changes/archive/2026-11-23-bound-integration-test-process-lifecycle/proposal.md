# Proposal

## Why

Integration tests need finite command, capture and cleanup behavior so hung processes cannot block a test or masquerade as expected failures. The additional Python runners, evidence protocols and review orchestration make this local assurance work harder to run without improving the product assertions; use Cargo directly and keep the necessary Rust regressions.

## What Changes

- Bound command execution, output capture, polling and teardown; keep timeout distinct from an ordinary exit status.
- Force-stop only verified sandbox-owned process instances, reap direct children and preserve Windows/Linux/macOS ownership capabilities.
- Require successful child/daemon-owning test paths to check explicit cleanup. Keep Drop bounded and non-panicking, with ordinary failure diagnostics rather than an externally parsed acceptance marker.
- Keep dev-only compiled process fixtures and regressions for hung commands, inherited pipes, retained ownership, cleanup refusal and cross-sandbox isolation.
- Keep the Windows console interaction regressions, but remove `HAND_REQUIRE_CONSOLE`, required/non-required modes, limitation-based skips and the external console marker protocol. Console creation, probe or behavior failure fails the Rust test.
- **BREAKING (developer tooling):** Remove the Python verification runner, evidence checker, scope auditor and their protocol-only tests/fixtures, including the required-host JSON policy. Do not port them to Rust or add an xtask, evidence service or substitute runner.
- Run fmt, clippy, tests and rustdoc directly through Cargo. Replace frozen-digest manifests, external evidence directories, mandatory Gate 2/3 reports and per-task proof templates with ordinary command results and code review.

## Capabilities

### New Capabilities

- `integration-test-runtime`: Finite command/capture/cleanup outcomes, verified process ownership and explicitly checked teardown in the CLI integration-test harness.

### Modified Capabilities

- `test-verification`: Direct Cargo verification without auxiliary scripting or machine-evidence protocols; unconditional strict Windows console tests; ordinary native-run summaries instead of manifests. Lifecycle requires native Windows/Linux, with macOS execution supplementary; download retains its three-host requirement. Local results do not establish CI-service protection.

## Impact

The existing `crates/test-support` dev-only package, `crates/hand/tests/common/` and affected integration callers remain in scope. Keep the approved fourth test-only Windows unsafe allowance and its rationale; production runtime changes are forbidden. Only the audit-site documentation in `crates/hand/src/spawn.rs`, `crates/hand/src/console.rs` and `crates/hand/src/sys/mod.rs` may change for that rationale. Ordinary review replaces the automated scope audit, not these source boundaries or the requirement to preserve business assertions. The human-approved compatibility follow-up also includes `crates/daemon/tests/common/mod.rs`: adapt its still-used disconnect classifier to current clippy without changing accepted connection errors, platform behavior or callers. This is a test-helper change, not permission for production or unrelated daemon edits.

Implementation removes the verification framework under `scripts/`, `crates/test-support/check_scope.py` and its Python tests. Update the shared console test helpers and retain their essential Rust failure regressions. Coordinate removal of the script-owned console fixture with its Rust consumers; do not remove product-protocol fixtures or test-internal latches/identity records.

Synchronize `AGENTS.md`, `README.md`, `doc/testing.md`, `doc/design.md`, the main test-verification spec and the existing download planning artifacts before considering script removal complete. These shared references are implementation follow-ups, not edits made during this planning update. Preserve download's native Windows/Linux/macOS requirement and leave historical archived artifacts unchanged.

Native Windows/Linux checks remain mandatory for lifecycle acceptance; cross-target linting is supplementary. Product macOS support and the documented macOS `/usr/sbin/lsof` cleanup prerequisite remain. Verification requires the native Rust toolchain and normal OS facilities, not Python or an external test service. No workspace-wide watchdog, automatic log-integrity check, digest-bound evidence acceptance or automatic detection of omitted cleanup assertions is promised. CI protected-check establishment, real hardware validation, deliberately escaping descendants and cleanup after external test-process abort remain outside this local change.
