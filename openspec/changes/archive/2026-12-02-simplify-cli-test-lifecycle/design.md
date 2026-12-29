# Design

## Context

See `proposal.md` for motivation and `specs/integration-test-runtime/spec.md` for the changed contract. The failed CI run recorded ambiguous lock ownership, not candidate identities; local lock-table experiments do not establish the exact CI cause. This change removes that discovery obligation rather than claiming a proven deduplication fix.

`common/process.rs` already owns direct `std::process::Child` instances, absolute deadlines and incremental `Capture`; its platform supervisors add Unix keeper groups or Windows retained descendant handles. `Lifecycle` reconstructs detached ownership during teardown. Existing foreground fixtures drive the same serving path as detached daemons, but foreground stderr goes to its configured stream rather than the product detached log.

Not everything in `test-support::process::windows` is tracking: `capture.rs` uses its `PeekNamedPipe` helper. `windows_console.rs` creates a ConPTY root with a native process handle, and currently adds `ProcessTree` to it. These consumers must be disentangled before deleting the backends. Product Windows detached spawn, including its breakaway fallback, is not changed.

## Goals / Non-Goals

- Keep the existing ownership registry and deadlines where they already live; reduce an owned entry to the direct process plus its IO state, rather than introducing another supervisor or resource graph.
- Preserve callers' complete-output, timeout, input-latch and checked-cleanup behavior. A small ownership model is not permission to weaken those contracts.
- Retain native IO support only where `std` cannot express the existing capture/console contract. No new dependency or arbitrary-PID termination adapter.
- Do not change production lifecycle, IPC, device, download, attachment or console behavior. Production-source cleanup is restricted to misleading unsafe-boundary documentation caused by deleting the support backend.

## Decisions

### 1. Direct process capabilities are the entire force-stop boundary

Remove `GroupPin`/Unix keepers and `ProcessTree`/Toolhelp adoption from ordinary spawn, wait, terminate and registry cleanup. Retain `Child::try_wait`, `Child::kill` and bounded reaping. Entries remain registered until the direct child and owned IO are actually released, including when timeout cleanup or Drop has failed. Do not drop outstanding ownership merely because the child has exited or one cleanup attempt failed.

The ConPTY test keeps the handle returned by its own `CreateProcessW`. Its existing local adapter force-terminates and checks that root only; it no longer enumerates children or duplicates an ancestry tree. The detached daemon created by the root receives product shutdown, not root-handle cleanup. Root handle closure is checked and occurs only after confirmed root exit. Console-close workers retain their existing finite acknowledgement and checked-retry behavior.

Rejected: deduplicating `/proc/locks`, adding retries, Windows Job Objects, process groups, or replacing tree scans with `kill`/`taskkill`. These preserve or expand the ownership problem the user approved removing. A reported PID remains a business assertion/diagnostic, not a termination capability.

### 2. Keep bounded nonblocking capture, not abandoned reader threads

Reuse `Capture`'s alternating nonblocking stdout/stderr drain. Preserve the execution, capture and cleanup defaults (30 seconds, 2 seconds and 10 seconds), enclosing-deadline propagation, incremental bytes and `TimedOut` distinction. Closing capture readers on expiry releases harness IO even if an unowned writer persists; it never changes timeout into the child's ordinary exit status. Normal completion still drains to EOF on both streams.

Move the small Windows pipe-readiness operation from `process/windows.rs` into a narrowly allowed `capture/windows.rs` module and redirect its caller. Preserve the Unix nonblocking setup. Delete process backends only after this move and the console migration. Prune dependency features only when no remaining consumer needs them; nonblocking capture and native console support remain supported.

Rejected: `read_to_end` threads whose handles are discarded at a deadline, redirecting every ordinary command to temporary files, or blocking stdin writes in the harness thread. The existing stdin EOF/keeper latch and completion-channel workers retain checked release; unsuccessful worker completion remains cleanup failure, not evidence that a dropped handle released resources.

### 3. Foreground-first migration is assertion-driven

Add or adapt a bounded ready-foreground helper in `Sandbox`, reusing `spawn_foreground`, `wait_for_running`, polling deadlines and ownership registration. Retain the guarded child for the test's lifetime. Redirect its stderr to a sandbox file (and its unneeded stdout to null), preserving failure diagnostics without a long-lived undrained pipe. Do not add a second daemon runtime abstraction or new product CLI option. Keep the existing piped foreground helper for tests that inspect incremental stderr/stdout.

The following is the migration boundary, not permission to delete assertions:

| Existing coverage | Fixture decision |
| --- | --- |
| `device_setup` and setup's ordinary real-daemon preconditions | Foreground; preserve staging, package, validation, rollback and stdout/stderr assertions. |
| `device_list` cold start and its cold-then-warm reuse chain | Keep detached/lazy startup; these cases explicitly prove which command created the reused daemon. |
| `device_list` answering-elsewhere refusal | Foreground initial daemon; retain endpoint/path, no-side-effect and unchanged-instance assertions. |
| `daemon_start` idle shutdown, reuse and different-runtime refusal | Foreground precondition where startup itself is not asserted; retain PID/started-at/endpoint comparisons. |
| `daemon_start` real start, log truncation and broken detached log startup | Keep real detached startup and its log/failure assertions. |
| `daemon_status_stop` running/dead status, stop idempotence and text output | Foreground; retain the original status shapes and stop semantics. |
| `lock_claim` stale bytes and real single-start contenders | Keep real startup/competition; do not prestart away contention. |
| `lock_claim` already-running refusal, environment fast path and foreground-before-bind failure | Foreground or existing stand-in as appropriate; preserve lock-before-bind and no replacement. |
| `recovery` abrupt death and stale socket replacement | Start foreground, record PID/socket, kill the retained child abruptly, finitely reap it, assert lock release and stale socket; then use real recovery start and compare new PID/endpoint. No normal stop before the stale-socket assertion. |
| `windows_daemon` pipe/state identity and reuse | Foreground where no detachment is asserted. |
| `windows_daemon` starter-pipe closure, restricted handle inheritance, lazy start and startup errors | Retain genuine detached/cold paths and finite capture assertions. |
| `windows_console` raw terminal behavior and survival after starter/console closure | Keep real ConPTY and detached-survival coverage; change only root cleanup ownership. |
| `foreground`, download, attachment and existing stand-ins | Keep their foreground/stand-in fixtures and stream, cancellation, boundary and business assertions; only shared ownership internals change. |

This is explicit detached coverage in existing tests, not a new mega-suite or wholesale conversion. A failed normal shutdown in these detached cases has the agreed failure-only cleanup policy. Idle-stop checks continue to observe status; they no longer require reconstructing detached process identities after a starter exits.

### 4. Checked shutdown has two paths, not ownership discovery

Keep normal lifecycle shutdown before resource cleanup and final observations. Use one absolute cleanup deadline for its subprocess attempts and observations; preserve existing finite worker budgets without resetting an enclosing deadline. Do not silently ignore a `daemon stop` timeout, unsuccessful exit, or malformed response.

- For a directly owned foreground daemon, attempt bounded normal shutdown and use the retained direct capability if it is still running. Final direct exit/reap, IO/worker release, valid not-running observation and lock freedom establish success. Force-stop can complete cleanup when its normal stop request failed; business assertions about the stop command itself are unchanged.
- For detached cases, stop only through the product command. A failed attempted stop is a checked failure even if later observations show lock freedom. An unavailable endpoint alone is not a success signal; check the product's valid stopped status and the exact sandbox lock. If shutdown remains uncertain, report it rather than searching for a process.
- If the daemon was already stopped by the business test or idle shutdown, confirm the stopped state and free lock without launching an unnecessary stop. Completed teardown is idempotent.

Regardless of detached stop failure, finitely release directly owned stop/status commands, capture and registered workers. Continue collecting cleanup errors rather than returning before direct-resource cleanup. Keep outstanding entries/worker handles for an explicit checked retry. Once explicit failure has retained a root, Drop must not erase that evidence, even if a subsequent best-effort cleanup releases resources. Drop reports failures without panicking; it does not reclassify a failed detached stop as success or add a hidden kill fallback.

Retained diagnostics include the root/log location, command arguments, timeout/exit distinction, partial output, last valid status, lock-probe result, unreleased resource and possible residual detached process. Never infer a PID target from this evidence. Existing scratch-root collision protection and checked file/lock errors remain.

Rejected: treating stop errors as harmless because the endpoint later disappears, checking only lock freedom, relying on CI worker containment, or making stderr marker scanning the test's acceptance mechanism.

### 5. Replace supervision assurance, not business assurance

`process_lifecycle.rs` currently mixes finite command/IO regressions with tree-adoption guarantees. Keep focused coverage for execution timeout, normal nonzero exit, enclosing polling deadlines, incremental/large dual-stream capture, inherited-writer timeout, stdin closure/latch, direct foreground kill/reap, sandbox isolation, retained-root cleanup failure, Drop without a second panic, worker checked retry and teardown idempotence.

Replace the detached stop-unanswered regression's forced-lock-release expectation with bounded checked failure and retained evidence. Use a directly owned lock-holder fixture to simulate uncertainty; after asserting the failure, the test explicitly releases its own fixture and checks that release. This tests the failure boundary without intentionally leaving a real detached daemon behind. Add malformed/unsuccessful stop observations to that focused behavior test as appropriate.

Delete late-grandchild adoption, multi-lock-holder discovery, PID-reuse/ancestry identity tests and forced-descendant termination expectations. Preserve their still-relevant no-unrelated-kill assertion using two directly owned sandboxes. The inherited-pipe and stdin fixtures must have a bounded release/self-termination protocol, so tests can request and check fixture completion without adding generic descendant tracking. A reader being closed is not that completion signal.

Remove fixture modes only after tracing workspace consumers. Preserve download-tool/resource fixture modes, fixture executable build/exclusion checks, and input/capture modes still used by `common`, `attach` or download regressions. Adjust a pipe-retention mode to release itself rather than leave a 30-second descendant; remove `starter`/`parent` when their tracking-only users are gone. Keep `lock-keeper` and `stop-unanswered` if used for bounded failure regressions. Do not expand fixture APIs for unrelated behavior.

### 6. Documentation and native acceptance stay truthful

Update `doc/testing.md` and `doc/design.md`, affected README text and existing unsafe-boundary descriptions to describe direct cleanup and the explicit residual-process limit. The remaining Windows test-support unsafe allowance covers only pipe readiness, not Toolhelp or process identity. Keep the product unsafe boundary unchanged; reconcile its descriptions in Cargo metadata and `spawn`, `console`, and `sys/mod` without runtime edits. Follow `rust-source-style`: remove outdated affected non-rustdoc explanations rather than adding safety/rationale comments; owning specs/design artifacts carry those contracts.

Run the four direct Cargo checks required by `test-verification` on native Linux and Windows. The shared harness also affects download assurance, whose required native macOS evidence remains required for this change, not replaced by cross-compilation. Run the focused lifecycle/fixture cases repeatedly on the available native host as a regression check, without creating a mandatory runner or evidence protocol. Record tested checkout, native host, commands and outcomes; unavailable hosts remain not verified. Local acceptance does not establish required-check protection or authorize commit, push, merge or archive.

## Risks / Trade-offs

- [Unresponsive detached daemons or descendants can survive a failed test] → Use foreground fixtures for ordinary tests, preserve retained diagnostics, and explicitly document the approved limitation on every host. No automatic residual-process reclamation is promised.
- [Accidental foreground conversion could erase cold-start, log or console-survival coverage] → Use the assertion-driven matrix above and review against `daemon-lifecycle`, `device-management`, `channel-management`, `product-plugin` and `test-verification`, not merely the changed lines.
- [Deleting Windows supervision could break nonblocking capture or ConPTY cleanup] → Extract pipe readiness and retain direct native-root operations before removing APIs; require native Windows execution.
- [A worker, inherited writer or blocked logger could outlive checked cleanup] → Preserve nonblocking IO, file-backed ordinary foreground logging, worker completion acknowledgement and bounded fixture release; failed completion retains state rather than reporting success.
- [Lock freedom/status can overstate what exited] → Treat them as sandbox daemon observations, not proof of all descendants' exit; only retained direct capabilities establish force-stop authority and direct-process completion.
- [The scratch-removal failure regression relies on a permission refusal] → Its premise holds for an unprivileged test process (measured on native Linux) and CI runs the workspace checks as an unprivileged user. A root test process makes the read-only child directory removable, so the case panics with an unhelpful `unwrap_err` instead of the loud premise message the suite uses elsewhere: `shortcut: no root-uid guard in this regression, upgrade with the native Windows/macOS acceptance round when that premise is exercised there`.

## Migration Plan

Implement support extraction, direct ownership, checked lifecycle and fixture conversions coherently before removing obsolete APIs. Update regression coverage and documentation, then run the required native checks. There is no product deployment or CI-service migration. If verification fails, fix the incomplete migration or revert this change as a unit; do not silently restore a host-specific tracker under the new spec. No unresolved scope decision is deferred to implementation.
