# Design

## Context

See `proposal.md` for motivation and source boundaries. The inspected checkout is `9498ffb` in `/home/huang/.herdr/worktrees/hand/code-cleanup`. The existing Linux baseline was generated with cargo-crap 0.9.0 over 936 functions. Static CC selects the five targets; coverage-adjusted CRAP identifies risk but must not silently replace those targets.

| Target | Source | CC | Linux coverage | Linux CRAP |
| --- | --- | ---: | ---: | ---: |
| `dispatch` | `crates/daemon/src/server.rs` | 60 | 97.4% | 60.1 |
| fixture `run` | `crates/test-support/src/fixtures/process_fixture.rs` | 53 | 0% reported | 2862.0 |
| `ChannelManager::lend` | `crates/daemon/src/channel/manager.rs` | 51 | 96.5% | 51.1 |
| `handle_connection` | `crates/daemon/src/server.rs` | 44 | 73.4% | 80.2 |
| `decode_value` | `crates/control-link/src/cbor.rs` | 32 | 95.0% | 32.1 |

The actual formula is `CC^2 * (1 - coverage / 100)^3 + CC`. Missing LCOV mappings are not proof of untested behavior. The fixture executable is compiled directly by the build script without coverage instrumentation; its library copy is analyzed but not exercised by those subprocesses. At assumed 0% coverage its score is `CC^2 + CC`, so splitting it still changes scores. Windows-only source has no native execution in the Linux report.

Host scope: the changed code is platform-neutral and preserves the fixture and download contracts. The connection service runs over Unix sockets and Windows named pipes, where a cancelled read previously produced a platform-specific failure (D14); native Windows execution of the named-pipe suites would be the direct evidence on that surface, and it is explicitly deferred by human ruling for this change (temporary). The deferral rests on the framing helpers being byte-for-byte unchanged, the pre-existing named-pipe suite at HEAD, and the transport-agnostic Linux regression; it remains a recorded limitation, not a completed verification.

`bench()` already offloads USB enumeration through `spawn_blocking`. The injected `Discovery::snapshot` runs synchronously and the production implementation just projects the returned boards. Its warning about blocking the single-thread runtime is an implementation constraint, not permission to weaken IPC concurrency. Archived Windows-support decision D14 explains a previous cancelled-pipe-read defect; the current reader uses readiness plus nonblocking reads.

## Goals / Non-Goals

**Goals:**

- Separate real responsibilities using small named private functions and, only where useful, small private data structures.
- Preserve the exact runtime and test-fixture behavior, including failures, cancellation and cleanup.
- Keep the five original entrypoints recognizable for review and metric comparison.
- Apply the agreed source style without replacing comments with verbose private rustdoc.

**Non-Goals:**

- A generic routing framework, boxed-future handler registry, new macro system, or new dependency.
- Redesigning lease ownership, changing recovery policies, transport adapters, queues or budgets.
- Lowering a number by hiding branch-heavy work in closures, suppressing analysis, or replacing the baseline.
- Splitting every CBOR scalar arm or cleaning every comment in the four source files.

## Decisions

### D1. Keep dispatch explicit and move repeated mechanics out

Retain the method-name match and `(Response, bool)` return contract. Route parameterized methods to small named, typed handlers, sharing parameter/response conversion only where it genuinely removes repetition. Use a simple private conversion from a domain `Result<T, DiscoveryError>` to `Response`; preserve method-specific protocol validation before invoking the service.

Keep status/stop handling and the unknown-method response explicit. Keep `device.list` parameter-free, including the distinction between null/omitted parameters and other values. Keep default-allowed parameter decoding only for the methods that currently allow it. Base64 and path validation must retain their error text, class and precedence and occur before hardware/channel side effects.

This favors visible method routing over a generic async `serve` abstraction whose lifetime bounds, boxing or closures make code harder to follow. Do not introduce async closures containing the old branch-heavy bodies: cargo-crap does not extract closure scores, so that would conceal rather than reduce complexity.

### D2. Separate fixture modes without changing the fixture boundary

Keep argument dispatch and mode handlers in the existing std-only source file. Extract substantial mode bodies into private named functions; leave already-simple arms simple. Preserve the early `args_os` handling of `download-resource` before collecting Unicode arguments. Keep `download-tool`'s separate observation/exit behavior, default `identity`, unknown-mode errors, all marker strings, flush ordering, waits, latches and inherited standard streams.

The identity mode must still embed the current entire fixture source using `include_str!("process_fixture.rs")`. Do not add fixture modules or change the thin `fixtures/process_fixture.rs` entrypoint, build script, product dependencies or install targets. Avoid an enum/parser framework or function-pointer registry solely to make routing look smaller.

### D3. Extract lend phases along existing lock boundaries

The transaction currently follows this sequence:

```text
shape validation
    |
reconcile_without_wait
    |
select current board [state lock, then release]
    |
wait for cached package -> resolve document -> resolve canonical group
    |
automatic board-conflict preflight [state lock, then release]
    |
    +--> empty group -> existing commit_board_lease
    |
validate ports + reserve all + send every Close [state lock]
    |
release lock -> await every close reply
    |
verify reservations + commit or rollback [state lock]
    |
release lock -> log success or trigger the existing recovery path
```

Extract shape/group resolution, reservation validation/mutation, and commit classification into focused private helpers. Prefer synchronous state helpers accepting the already-locked state for locked phases, rather than helpers that acquire hidden locks. Use a small named acquisition context only if it prevents long ambiguous tuples; retain the existing owner/group identity and `Commit` outcomes.

Preserve these ordering constraints:

- Shape validation happens before reconciliation; current-board selection before package waiting; document resolution before any close or grant.
- Active-lease/reservation conflicts precede the relevant offline refusal. Direct and automatic modes keep their distinct offline and board-exclusivity rules.
- All close commands are sent under the existing reservation lock before any reply is awaited. No state or reconciliation lock is held while waiting for close replies.
- Preserve the `Arc` group identity used by `Arc::ptr_eq`; do not reconstruct an equivalent but different allocation between reservation and commit.
- Lost reservations/uncertain close outcomes do not authorize recovery. Abandoned owners and competing automatic-board commits roll back only after definitive closure, then use the current recovery path.
- Publication of the whole group and active lease remains atomic under one lock. The no-UART path remains separate and does not borrow or reopen UARTs.

A monolithic helper containing the entire old transaction would merely move the hotspot; a new transaction/RAII framework would risk changing drop/cancellation semantics. Neither is the chosen approach.

### D4. Separate connection service modes while retaining one lifecycle owner

`handle_connection` continues to own the connection guard, owner identity, connection-count logging and final asynchronous lease cleanup. Extract ordinary request processing and the dedicated attachment loop into private async helpers. Preserve all owned read buffers and pending-line ownership across helper calls. Successful attachment remains dedicated; a failed attach leaves ordinary service active.

Keep the dispatch future awaited in the same task. Do not spawn detached work or replace cancellation with a timeout. Keep the pending-line cap and arrival order, the existing behavior at that cap, notification response suppression and the lease-method id exception. A peer disconnect abandons queued board work, while an already-started provision retains its existing completion behavior.

For attachment service preserve:

- One writer; selects only await reads/delivery, with writes after selection.
- The live input/delivery select, then the existing input-end input-first/drain-only alternation with its biased input pass.
- Refusal of already-buffered late input, progress despite a continuously writing client, empty deliveries, terminal domain errors and subscription removal.
- Ordinary EOF without input-end does not acquire drain behavior.

For framing preserve readiness plus `try_read`, `WouldBlock` retry, byte retention across cancelled awaits, UTF-8 failure and newline consumption. Do not replace this with a convenient but cancellation-unsafe `read_line` on split pipe halves.

Helpers return to the original cleanup owner on ordinary exit. Drop the attachment before releasing the owner's leases; disarm the guard only on successful release, leaving the current synchronous fallback armed on failure or task abort. Preserve existing connection-counter behavior rather than adding a separate RAII counter fix.

### D5. Keep CBOR's type match; make only the repeated error adapter local

Keep the readable scalar/type match. Replace repeated library decode-error mapping with a small private adapter accepting `Result<T, minicbor::decode::Error>` and returning the existing domain result. Keep recursion, definite-length checks, integer range handling, entry order and the sequence key-decode -> key-type validation -> duplicate detection -> value-decode.

Do not add a broad public `From` conversion, change the encoder, replace ordered entries with a hash map, preallocate from untrusted lengths, or introduce one helper per scalar type. The adapter still leaves `?` decisions at callers, so no decrease from CC 32 is promised. This target is intentionally a bounded readability cleanup rather than forced metric reduction.

### D6. Put valid explanations in OpenSpec; keep rustdoc minimal

The source-style delta owns the policy. Behavior remains in capability specs; this design owns implementation constraints. Use the following mapping rather than copying narrative comments into rustdoc:

| Removed explanation | Durable home |
| --- | --- |
| Parameter-free device listing and metadata-only projection | Existing `device-management` requirement for parameter-free `device.list`; D1 and Context here |
| CBOR key types, definite lengths, duplicate rejection | Existing `control-link` payload subset, canonical encoding and unknown/missing member requirements; D5 here |
| Reservation/close/commit, ownership, offline precedence, recovery | Existing `channel-management` lend/ownership/recovery requirements; D3 here |
| Cancellation-safe reads and pipelined framing | `ipc-protocol` delta; D4 here; archived D14 remains history |
| Input-end refusal and drain progress | Existing `channel-management` attachment notifications and end-of-input requirements; D4 here |
| Stop response and graceful shutdown | Existing `daemon-lifecycle` stop requirement; keep the pipelined-stop test and D4 ordering |
| Fixture source freshness, inherited pipes, latches and non-Unicode resources | Existing `integration-test-runtime` contracts and `doc/testing.md` background; D2 here |

Remove non-rustdoc comments in the target functions and directly changed/extracted helpers. Remove private helper rustdoc in that scope, including explanations transferred from framing/board-lease helpers. Do not shorten essential public invariants merely to hit a line count. Do not add rustdoc because a page would otherwise be empty. Public methods may have no rustdoc when signatures are sufficient.

During apply, replace only the root `AGENTS.md` section with:

```markdown
## Rust comments and rustdoc

- Code carries no non-rustdoc comments. Behavior explanations live in the owning
  OpenSpec specs; implementation rationale, constraints and trade-offs live in
  OpenSpec design artifacts. Do not rewrite specs to justify an implementation
  accident.
- Keep rustdoc only on public items whose signature cannot adequately express
  the contract, plus concise scenario descriptions on test items. Non-test
  implementation items carry no rustdoc. State only essential behavior and
  non-obvious error, panic, invariant or concurrency conditions, with valid
  links where needed. Do not restate signatures, narrate implementation
  history, or duplicate rationale that belongs in OpenSpec.
- Verify with `cargo doc --workspace --no-deps --document-private-items`.
```

This applies to future edits, not a retroactive whole-repository cleanup in this change. Do not edit any other guidance section or the global agent file.

### D7. Evaluate the whole extraction, not just the old entrypoints

With unchanged cargo-crap 0.9.0/default analysis settings, require static CC to decrease for `dispatch`, fixture `run`, `lend`, and `handle_connection`. Use CC 20 as the upper bound for those entrypoints and newly extracted helpers. For `decode_value`, require CC no greater than 32; the small error adapter must remain straightforward. If a bound cannot be met without fragmentation or changed semantics, stop and seek a plan revision rather than silently weakening it.

Run fresh same-host LCOV and compare against the saved Linux baseline. Match retained functions by file/name, account explicitly for extracted/moved code, inspect every new helper and do not call deletion of an old entry an improvement by itself. Require no genuine CC/CRAP regression in preserved functions and a readable, lower-complexity decomposition; coverage-only changes caused by shifted line spans require examination, not a blind `--fail-regression` exemption. Recheck suspect differences with the same host/tool/test scope. Do not hide regressions or erase business assertions to stabilize scores.

The fixture's missing instrumented subprocess coverage and Windows/build-script mapping gaps remain measurement limitations. Some new fixture helpers can still exceed CRAP 30 at assumed 0% coverage despite reasonable CC; do not claim otherwise or add an allowlist. Cross-host reports are host-specific and must not be passed through a Linux baseline as cross-host regression evidence.

## Risks / Trade-offs

- **Lock lifetime or `Arc` identity changes during extraction** -> Keep lock acquisition/release visible and preserve the close-ack, abandoned-owner, competing-download and uncertain-close tests.
- **Helper lifetimes change read cancellation or drop order** -> Preserve the same task and owned buffers; add a deterministic partial-line cancellation regression and run the real named-pipe slow-dispatch suite.
- **Small functions become fragmentation or metric gaming** -> Retain explicit matches, use semantic names, review helpers as well as entrypoints, and avoid branch-heavy anonymous closures.
- **Removal of warnings loses valid knowledge** -> Use D6's mapping before deletion; retain minimal caller-visible public contracts and flag stale claims instead of making them normative.
- **Coverage score deltas are affected by source spans and native host** -> Compare fresh same-host results, retain the original baseline and distinguish missing mappings from measured zero coverage.
- **Deferred Windows verification leaves the named-pipe surface evidenced only indirectly** -> The deferral is explicit and temporary by human ruling; it rests on byte-for-byte unchanged framing helpers, the pre-existing named-pipe suite at HEAD and the transport-agnostic Linux regression, and the workflow follow-up records the obligation to run the deferred Windows suites when a host is available. Target compilation never substitutes for native execution of a declared host.

## Migration Plan

There is no state/data/wire migration. Apply one responsibility extraction at a time and run its existing regression family before proceeding. All final gates run on native Linux; Windows native verification is explicitly deferred by human ruling (temporary, remains not verified): `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo doc --workspace --no-deps --document-private-items`. Linux tests use `TMPDIR=/tmp` as documented.

Run the focused slow-dispatch, channel/control/lease, CBOR, fixture, process-lifecycle and download suites before the final workspace gates. Preserve exact CBOR fixture bytes and fixture product exclusion. Generate fresh LCOV and metric reports under a scratch/target location, without rewriting `crap-baseline.json`.

If extraction changes observable behavior, revert the affected extraction and retain the independent valid documentation/policy work; do not redefine the behavior to accept the regression. No commit, push, merge, sync or archive is part of implementation acceptance here.
