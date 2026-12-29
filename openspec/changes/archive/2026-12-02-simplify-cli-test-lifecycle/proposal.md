# Proposal

## Why

Main-line CI at `97f2f9a` failed after the `device setup` business assertions passed because teardown could not establish a unique detached lock holder. The CLI harness currently makes ordinary commands pay for Unix group keepers and Windows descendant adoption; simplify its responsibility to directly created process instances instead of repairing those discovery mechanisms.

## What Changes

- **BREAKING (test assurance):** Remove automatic descendant adoption, process-group termination, detached lock-holder discovery and PID-based force-stop. Cleanup force-stops only directly created processes through their retained `Child` or native console process handle.
- Prefer directly owned `daemon start --foreground` fixtures or existing stand-ins for tests that do not assert cold start or detachment. Preserve genuine detached startup, lazy-start, logging and starter/console-survival cases as explicit lifecycle coverage, without introducing a new suite merely to move files.
- Detached cases use bounded product `daemon stop` and observable shutdown/lock checks. If an attempted stop fails or shutdown remains unconfirmed, fail checked teardown and retain the sandbox and diagnostics; do not use a PID, log, process table, `kill`, `taskkill` or Job Object as fallback.
- Preserve absolute execution/capture/cleanup budgets, timeout-versus-exit semantics, incremental output, stdin latches, checked worker/IO release and finite non-panicking Drop. Close owned capture readers on capture timeout instead of waiting for or adopting their writers.
- Keep real CLI and daemon behavior assertions. Exercise stale-endpoint recovery by abruptly killing a directly owned foreground daemon before the real recovery start, avoiding a detached PID kill without losing the recovery scenario.
- Remove the Unix/Windows process-supervision backends and tracking-only fixtures/tests. Preserve and isolate the existing pipe-readiness helper and native ConPTY direct-root cleanup; this is not a promise that terminal and nonblocking IO can be implemented entirely with `std`.
- Explicitly defer forced cleanup of unowned descendants and unresponsive detached daemons on every host. Such processes can remain after a failed test; neither a free lock nor an unavailable endpoint proves all descendants exited, and CI worker disposal is not assumed.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `integration-test-runtime`: Define direct-process ownership, bounded detached shutdown without force-stop, foreground-first fixtures with preserved lifecycle coverage, and aligned limits on descendant cleanup.

## Impact

Implementation reaches `crates/hand/tests/common/{process,lifecycle,mod,threads}.rs`, `process_lifecycle.rs`, the real-daemon cases in `daemon_start`, `daemon_status_stop`, `device_list`, `device_setup`, `foreground`, `lock_claim`, `recovery` and `windows_daemon`, and the `windows_console` direct-root adapter. Existing download, attachment, stand-in and console callers must retain their IO and business contracts.

Support changes cover `crates/test-support/src/{process,capture,lib}.rs` and their module files, the process fixture and its consumers, and dependency feature cleanup. Update `doc/testing.md`, `doc/design.md`, affected README guidance and the existing unsafe-boundary descriptions in Cargo metadata and `crates/hand/src/{spawn,console,sys/mod}.rs`; production-source edits there are documentation-only. Keep fixture compilation, product exclusion and all other production behavior unchanged. No new dependency, production command/option, test supervisor or CI-service change is introduced.

Native Windows and Linux lifecycle checks remain required. Changes reaching download assurance also require its existing native macOS checks; missing required hosts cannot be replaced by target compilation. Main `daemon-lifecycle`, device, download, console and verification contracts are not weakened by this proposal.
