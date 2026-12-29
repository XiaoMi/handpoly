# Design

## Context

See proposal.md for motivation. The lifecycle implementation already adds dev-only fixtures, guarded commands, owned-process cleanup and checked shutdown. This revision preserves those safety mechanisms and simplifies verification around them; it does not describe the pre-lifecycle harness as the current implementation.

Production Windows detached creation preserves the starter as parent despite job breakaway. Unix detached creation uses a separate process group without creating a new session. The daemon holds its exact sandbox state lock throughout its lifetime. These facts support test-only ownership checks without changing production spawn behavior.

Before this simplification, the repository contained a Python workspace runner, evidence consumer, scope auditor, host-policy JSON and associated tests/fixtures. Windows console tests use a strictness environment switch and an external event protocol, even though no runtime limitation is approved. Shared documentation, agent instructions and download planning reference this framework and must be reconciled when it is removed.

## Goals / Non-Goals

**Goals:** Keep finite command/capture/cleanup outcomes and verified process ownership across Windows/Linux/macOS; make normal Rust test results authoritative for checked teardown and console behavior; run verification with Cargo and ordinary code review. Lifecycle requires native Windows/Linux execution, with macOS supplementary. Reuse the dev-only fixtures for download.

**Non-Goals:** A Python-to-Rust port, xtask, replacement runner, evidence service, digest/manifest protocol, automatic scope reviewer or mandatory multi-agent gate process. Do not change product behavior, kill by guessed PID/name, promise whole-workspace watchdog coverage or guarantee cleanup after external test-process abort. Deliberately escaping descendants remain outside the ownership guarantee; capture still times out and uncertain cleanup cannot report success. Local results do not establish CI-service protection.

## Decisions

### D1. Preserve distinct outcomes and one absolute deadline

Keep guarded command/child APIs. Return normal `std::process::Output` only for completed commands; timeout remains a distinct error even if force-stop produces a familiar failure code.

The normal execution budget is 30 seconds including spawn, wait and stream capture. After direct exit, capture receives at most 2 seconds within the original execution deadline. Cleanup has 10 seconds total, with at most 2 seconds for graceful stop. Polling attempts use no more than the enclosing loop's remaining budget: reserve the smaller of the normal cleanup limit and one quarter of the attempt budget, and pass the same absolute deadline through execution/capture/cleanup. Incomplete attempt cleanup returns an error and retains ownership for later explicit shutdown, never a fresh teardown allowance.

Keep cancellable/nonblocking capture and bounded worker completion; no unconditional reader join or blocking-runtime disposal may extend the budget. Preserve incremental output, test-internal latches and retained stdin-writer access needed by download tests. These are assertions and synchronization tools, not an evidence framework.

Why retain this machinery: an ordinary command timeout alone does not bound descendant-held pipes or prevent a killed status from satisfying an expected-failure assertion. Rust regressions must exercise those shapes, not only a sleeping direct child.

### D2. Preserve dev-only fresh fixtures

Keep `hand-test-support` under `crates/test-support`, `publish = false`, workspace lints and a `hand` dev-dependency. Its build script uses Cargo's `RUSTC` to compile the thin std-only fixture entrypoint into the current `OUT_DIR`, tracking source changes and replacing stale outputs. Keep the fixture logic in normal library modules so Rust tests and clippy exercise it. Tests do not recursively invoke Cargo.

Native fixture compilation must succeed. Non-native compile-only builds explicitly expose fixture execution as unavailable; they must not reuse a host binary or silently count as execution. Supplemental Windows-target clippy on Linux remains possible without an MSVC linker. Executing an additional non-host runnable target remains a deferred tooling capability, not a removed product target.

The process fixture supports hangs, inheriting descendants, stdin EOF, progress and identity observations. Keep its keeper mode for Unix group ownership. Product build/install must not include support as a normal dependency or install fixture binaries. Check that through ordinary Cargo dependency/build/install commands and review; do not add a metadata checker or runner.

### D3. Preserve Windows retained-handle ownership

Spawn tested CLIs directly, retaining their process handles before wait/reap. For descendant adoption, open and retain the candidate handle, check creation time against its own verified parent's lifetime and recheck its parent in a second Toolhelp snapshot. A grandchild born after starter exit remains eligible when its retained parent's lifetime corroborates it. Repeat adoption within the same cleanup deadline without a silent depth limit.

Terminate and finitely wait through verified handles. Snapshot/open/identity failures fail closed; a held lock without verified ownership is a cleanup error. Diagnostic PIDs and executable names never establish kill authority.

Keep the approved fourth unsafe allowance narrowly confined to `hand-test-support::process::windows`, with per-call safety and handle-ownership rationale. The three pre-existing allowances remain unchanged. Synchronize rationale only in Cargo metadata, `doc/design.md` and the existing audit-site documentation of `crates/hand/src/spawn.rs`, `crates/hand/src/console.rs` and `crates/hand/src/sys/mod.rs`; do not modify production imports, signatures or runtime expressions.

Why retain handle and snapshot checks: a bare PID can be reused, and a Job Object alone does not cover a daemon that breaks away. Ordinary review replaces the scope script, not these identity invariants.

### D4. Preserve Unix ownership and pinned groups

Guarded commands use a directly owned keeper as a separate group leader, with stdin retained and child identity unreaped until cleanup finishes. Commands join that test-owned group. Cleanup terminates the pinned group, reaps direct children and verifies resource release within its deadline. An unexpectedly exited keeper invalidates ownership and fails closed. Foreground cleanup never targets the harness's own group.

Detached daemons use the exact sandbox lock for discovery. Linux correlates device/inode with lock-holder observations and revalidates any descriptor-scan fallback. macOS uses a bounded `/usr/sbin/lsof` query for that file, with group-leader/session checks and lock rechecks; absence, errors or ambiguous output are failures, not an empty-owner success.

Join the verified detached group with a directly owned keeper, then recheck holder and group identity before termination. The keeper pins group identity against reuse. Terminate only the verified group, reap the keeper and verify group/capture/lock release. No log-PID kill, private macOS API or production spawn change is introduced.

Why retain this machinery: detached daemons outlive their guarded starter. The keeper is a compiled Rust fixture, not a shell utility. The existing macOS lsof prerequisite remains an OS-specific test prerequisite, not Python or a product dependency. Native macOS execution is supplementary and must be reported as not verified when unavailable.

### D5. Let checked Rust results determine cleanup success

Every successful path that owns a child or daemon checks explicit shutdown, directly or through a result-checking scope helper. Shutdown is idempotent after success, and failure retains verified owners and diagnostics for a bounded checked retry. Review all callers, not just edited lines, while preserving business assertions.

Drop remains bounded, non-panicking emergency cleanup with ordinary diagnostics. Remove the externally parsed `HAND_TEST_CLEANUP_FAILURE` acceptance contract; a printed warning is not automatically a failed libtest case. Do not add a log scanner, global failure registry or panic-on-Drop mechanism to replace it. Missing explicit cleanup checks are a caller defect found through ordinary review, not an automatically detected condition promised by this change.

Keep negative/unwind regressions in subordinate processes when needed to isolate panic or intentional cleanup failure. The parent asserts expected failure, retained ownership and later checked release, then cleans up all retained fixtures. There is no external-marker exception or rule against printing a particular protocol token because the protocol is removed. Delete scratch data only after verified release.

### D6. Make Windows console tests unconditional

Keep ConPTY-driven tests of the actual `hand channel attach` binary with a named-pipe stand-in. Assert immediate byte delivery without Enter, literal-prefix/Ctrl-C handling, clean escape exit and delivery already issued before exit reaching output. No real board or serial device is needed. These tests do not directly prove restoration of the prior console mode, so documentation must not claim that coverage.

Keep a small independent console-client startup/output check to distinguish test-environment failure from application failure. Both fail the Rust test. Remove `HAND_REQUIRE_CONSOLE`, required/non-required parameters, limitation allowlists, skip branches and their policy-only regressions. Remove the console STARTED/COMPLETED/SKIPPED acceptance protocol and discovery accounting. Keep essential probe/behavior failure tests without recreating that policy framework.

Coordinate the Rust consumer of `scripts/fixtures/console-markers.json` with fixture removal; deleting the scripts tree alone would leave a broken Rust test. Use bounded capture/waits and checked shutdown as for other integration tests. On supported native Windows, ordinary `cargo test` executes strict assertions without an environment flag. Other hosts keep their native terminal coverage rather than pretending to execute ConPTY.

### D7. Use direct Cargo checks and ordinary review

Run these commands directly on each required native host:

```text
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps --document-private-items
```

Focused `cargo test -p hand-test-support --lib` and `cargo test -p hand --test process_lifecycle` remain useful while implementing. Windows-focused tests include `windows_daemon`, `windows_attach`, `windows_console` and `windows_device`. Linux uses `TMPDIR=/tmp` for lifecycle tests. Cross-target clippy is optional supplemental compile-only information, not a required third verification pipeline or substitute for native execution.

Describe the tested checkout, host, commands and results in ordinary text or command output. Unexecuted checks are not verified. Changed implementation inputs require affected checks to rerun; there is no frozen-SHA ceremony, input-digest validator, mandatory external directory or machine-readable manifest.

Use ordinary review for ownership safety, complete caller cleanup, preserved assertions, dev-only dependency wiring and production-source boundaries. No TASK/FILES/VERIFY/OUTPUT/RESULT template, line-cited proof dossier, mandatory dual reviewer report or Gate 2/3 coordinator process is required. OpenSpec strict validation remains a planning check, not an extra runtime test framework. This update makes no claim that a service enforces protected merges.

### D8. Remove the framework and synchronize shared consumers

Remove `scripts/verify-workspace.py`, `scripts/check-test-evidence.py`, `scripts/evidence.py`, `scripts/required-hosts.json` and their framework-only tests/fixtures. Remove `crates/test-support/check_scope.py` and its Python unit tests. Do not migrate them to another language or keep a second accepted evidence format. Keep product fixtures, fixture build scripts and test-internal data/latches.

Synchronize `AGENTS.md`, `README.md`, `doc/testing.md`, `doc/design.md`, the main test-verification spec and the existing `cover-download-on-windows` planning artifacts with direct Cargo checks. Preserve download's real behavior assertions and required three native hosts; replace its Python cold-build convenience with Cargo's `--target-dir` option, not a new helper script. Historical archived artifacts describe their past workflow and are not rewritten.

The console helper/policy files are now explicitly in scope for this simplification. The previous locked-policy/path-anchor auditor exceptions and machine-host matrix are obsolete. Production runtime remains out of scope; the three documentation-only source exceptions in D3 remain narrow. Shared-file synchronization must land with removal, so no live instructions or Rust consumers depend on deleted tooling.

### D9. Adapt the still-used daemon test disconnect classifier

The human approved adding `crates/daemon/tests/common/mod.rs` after native Linux workspace clippy found `needless_bool` in the existing `is_disconnect` helper. Its callers use the classification to treat a closed peer as EOF; deleting it would remove needed test behavior. Preserve the helper and callers, simplifying the boolean expression rather than suppressing lint or changing error handling.

On every host, `ConnectionReset` and `BrokenPipe` remain disconnects. Windows additionally accepts raw named-pipe errors 109, 232 and 233. Other errors must remain errors. Keep the platform-specific error mapping, add small Rust classification regressions in the same test-helper file, and execute them and workspace checks on native Windows and Linux. No production code or additional daemon paths are added to scope.

## Risks / Trade-offs

- Removed workspace runner -> no outer watchdog or externally aborted process-tree containment is promised; keep finite process operations inside the test harness.
- Removed log scanner -> Drop diagnostics alone do not fail a passing test; enforce explicit checked cleanup at every successful owning call site.
- Removed digest/manifest checks -> no automatic proof against stale inputs or tampered logs; report actual execution honestly and rerun affected checks after changes.
- Removed automatic scope audit -> review source boundaries and preserved assertions normally; script removal is not permission for unrelated production edits.
- Console environment cannot create ConPTY -> the native Windows test fails, not skips; investigate supported-host setup or test/product defects.
- PID/group reuse and ownership ambiguity -> retain pinned identities, rechecks and fail-closed Rust regressions on both required hosts.
- macOS lsof unavailable or ambiguous -> cleanup fails explicitly; unavailable supplementary native execution remains not verified.
- Shared script/fixture references -> reconcile agent instructions, public docs, main spec, console Rust consumers and download planning before removal is complete.

## Migration Plan

The planning-only revision precedes implementation and does not itself change code, scripts, main specs or agent instructions. During implementation, task status records completed work and actual checks; shared references are reconciled with framework removal.

During implementation, remove the verification framework and synchronize its shared consumers, simplify console policy while keeping behavior assertions, and check all successful owning call sites. Preserve and run fixture/ownership/lifecycle regressions. Verify dependency/build/install exclusion with Cargo, then execute native Windows/Linux workspace checks and ordinary review. Leave unavailable supplementary macOS execution visibly not verified.

Rollback restores tooling and all of its live references together; do not leave a partially removed framework. No product state or protocol migration is involved. Commit, push, merge and archive are separate human-directed actions, not automatic verification steps.
