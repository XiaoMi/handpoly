# Tasks

Implementation requires a separate apply request. Follow `design.md`'s fixture matrix and the `integration-test-runtime` delta. Remove obsolete APIs only after their callers are migrated; transitional compatibility does not authorize retaining tracking in the final implementation.

No native Windows or macOS host is reachable from this checkout, so tasks 5.2 and 5.3 cannot be executed here. Cross-target compilation is a compile check only, never execution.

## 1. Direct ownership and bounded IO

- [x] 1.1 Move Windows pipe readiness into a narrow `capture/windows.rs` boundary, retaining the Unix nonblocking setup and complete/incremental capture. Verify: `cargo test -p hand-test-support && cargo check -p hand-test-support --all-targets --target x86_64-pc-windows-msvc`
- [x] 1.2 Reduce shared command ownership to the direct `Child` and owned IO: remove keeper/tree operations from ordinary spawn, wait and kill while retaining absolute budgets, partial diagnostics and incomplete-cleanup registry entries. Verify: `cargo test -p hand --test process_lifecycle`
- [x] 1.3 Replace the ConPTY root's `ProcessTree` with its retained native root handle and bounded root exit/close checks, keeping console-close acknowledgement and detached-survival assertions. Verify: `cargo check -p hand --all-targets --target x86_64-pc-windows-msvc` (native execution remains task 5.2)
- [x] 1.4 Update affected capture and console ownership documentation without changing production runtime. Verify: `cargo doc --workspace --no-deps --document-private-items`

## 2. Checked lifecycle and foreground fixtures

- [x] 2.1 Adapt the existing foreground helper into a retained, bounded-ready business fixture with file-backed diagnostics and no undrained long-lived pipe. Keep focused regression tests in `process_lifecycle.rs` proving the answering process is the directly created child, diagnostics remain available, and checked cleanup reaps it; reject a different already-running daemon rather than claiming foreground readiness. Verify: `cargo test -p hand --test process_lifecycle business_foreground_fixture && cargo test -p hand --test device_setup no_port_reports_the_board_and_the_published_path -- --exact`
- [x] 2.2 Replace detached discovery and force-stop teardown with bounded product stop, validated responses, stopped-status and exact-lock observations, preserving the direct-foreground force-stop path; add a focused regression showing a detached stop timeout or unsuccessful response causes checked failure with retained evidence even if later observations improve. Verify: `cargo test -p hand --test process_lifecycle`
- [x] 2.3 Ensure stop failure still releases directly owned commands, capture and registered workers; preserve incomplete state for checked retry, idempotent successful teardown and a non-panicking Drop that cannot erase retained evidence. Verify: `cargo test -p hand --test process_lifecycle`
- [x] 2.4 Migrate stale-endpoint recovery to abrupt kill through a retained foreground child, bounded reaping and lock release before the real recovery start. Verify: `cargo test -p hand --test recovery`
- [x] 2.5 Replace `process_lifecycle` adoption, discovery and forced-descendant expectations with direct-ownership and failure-only detached-cleanup assertions; keep timeout, large/incremental capture, polling, stdin and sandbox isolation coverage, and give inherited-writer and input fixtures bounded release with completion observable apart from closed readers. Verify: `cargo test -p hand --test process_lifecycle`
- [x] 2.6 Document foreground-first ownership, checked detached failure, diagnostic retention and the explicit possible-residual-process limit in `doc/testing.md` and `doc/design.md`. Verify: `rg -n -i 'residual' doc/testing.md doc/design.md` prints the stated limit and no line promises descendant termination or automatic CI reclamation

## 3. Preserve business and genuine detached coverage

- [x] 3.1 Migrate ordinary real-daemon preconditions in `device_setup` and the answering-elsewhere `device_list` case to foreground ownership, keeping the cold list/reuse chain on real lazy startup. Verify: `cargo test -p hand --test device_setup --test device_list`
- [x] 3.2 Migrate ordinary `daemon_start` idle, reuse and elsewhere preconditions and the `daemon_status_stop` status/stop cases according to the matrix, preserving genuine detached startup, log truncation and detached-log failure. Verify: `cargo test -p hand --test daemon_start --test daemon_status_stop`
- [x] 3.3 Migrate eligible `lock_claim` preconditions while retaining real stale-lock startup and single-start contention. Verify: `cargo test -p hand --test lock_claim`
- [x] 3.4 Migrate eligible `windows_daemon` identity/reuse preconditions while retaining lazy startup, starter-pipe closure, restricted handle inheritance, startup errors and console survival. Verify: `cargo check -p hand --all-targets --target x86_64-pc-windows-msvc` (native execution remains task 5.2)
- [x] 3.5 Check every remaining shared caller and fixture, including `foreground`, channel/attachment, download/tool, stand-in and output-mode tests, without weakening fixture build or product-exclusion checks. Verify: `cargo test -p hand`
- [x] 3.6 Review migrated assertions against `daemon-lifecycle`, `device-management`, `channel-management`, `product-plugin` and `test-verification`, and reconcile affected README and testing guidance; every successful owning path checks cleanup and no cold, log or survival assertion was replaced by prestarting a foreground daemon. Verify: `cargo test --workspace`

## 4. Remove obsolete supervision surfaces

- [x] 4.1 Delete the Unix and Windows tracking backends and the unused `GroupPin`, `ProcessTree`, discovery, `live_daemons`, descendant-wait and sandbox detached `force_stop` APIs after caller migration. Verify: `! rg -n 'GroupPin|ProcessTree|live_daemons|peer_pid' crates && cargo test -p hand-test-support`
- [x] 4.2 Delete only tracking-exclusive fixture modes and unused dependency features, with no new dependency or external kill tool. Verify: `cargo test -p hand --test download --test download_tools && cargo test -p hand-test-support`
- [x] 4.3 Reconcile obsolete unsafe-boundary descriptions in Cargo metadata, affected README/design/testing text and `crates/hand/src/{spawn,console,sys/mod}.rs`, keeping production changes documentation-only; the final support unsafe boundary is pipe readiness, not process tracking. Verify: `rg -n 'unsafe' Cargo.toml crates/hand/src/spawn.rs crates/hand/src/console.rs crates/hand/src/sys/mod.rs && cargo doc --workspace --no-deps --document-private-items`

## 5. Native integration acceptance

- [x] 5.1 On native Linux, run the workspace checks. Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo doc --workspace --no-deps --document-private-items`
- [ ] 5.2 On native Windows, run all four workspace checks plus focused `process_lifecycle`, `windows_daemon` and `windows_console` tests with real console interaction and no skips. Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo doc --workspace --no-deps --document-private-items && cargo test -p hand --test process_lifecycle --test windows_daemon --test windows_console` on a native Windows host; target compilation does not complete this task
- [ ] 5.3 Because shared ownership changes reach download assurance, run all four workspace checks and focused download/tool regressions on native macOS as `test-verification` requires. Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo doc --workspace --no-deps --document-private-items && cargo test -p hand --test download --test download_tools` on a native macOS host; missing macOS execution leaves download acceptance incomplete
- [ ] 5.4 Repeat the focused lifecycle and fixture regressions on native Linux and Windows to check the intermittent-cleanup boundary. Verify: `cargo test -p hand --test process_lifecycle --test recovery --test device_setup --test foreground --test lock_claim` twice in a row on each native host both pass; Linux-only repetition does not complete this task
- [ ] 5.5 Review the complete implementation against proposal, delta and design, required-host results and approved source boundaries; residual-process limits stay explicit and no tracking or PID fallback returns. Verify: `openspec validate simplify-cli-test-lifecycle --strict && git status --short`
