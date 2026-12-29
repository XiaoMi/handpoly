# Design

## Context

See `proposal.md` for motivation. This assessment uses local source and the already observed MR !20 failure/retry, not additional pipeline actions or a claim that unrelated CI failures share this cause.

The relevant implementation is small but spans two boundaries:

- `server.rs::serve_inner` constructs shared state and starts `warm_sweep`; the latter sleeps for the configured interval, awaits `bench`, then awaits `warm_bench`.
- `State.warming: Option<Duration>` also controls request-triggered warming and the cold `device.run` fill wait (`interval + FILL_WAIT_SLACK`). Injecting scheduling must not change those semantics.
- `bench` uses `spawn_blocking`. `warm_bench` awaits any required package read but only enqueues script warm-ups; the board worker executes those separately.
- `FakeBench.reads` increments when enumeration begins, before the scan's fill/enqueue decisions finish. It is an observation, not a completion barrier.
- `Control` serializes turns per board session. A subsequent completed call can observe work enqueued before it without an extra read or a new protocol operation.
- The merged `a_sweep_follows_the_board_and_the_digest` test runs the affected case after the replug case. Its `case_local` helper supplies a local task set, not a separate runtime per case.
- Before this change, `SLOW = 200 ms` had one use: this affected case, and the changed case now carries `NOMINAL = 200 ms` (fill budget) beside `TICK = 20 ms` for the scheduler regressions. `NEVER = 1 hour` still enables warming and its request effects; it merely makes periodic sweeps unlikely within a normal test run. Existing periodic callers include the shared daemon fixture and `serve_channel.rs`.

The product contracts already cover read purity, call-before-sweep warming suppression and digest preservation. They are not rewritten to accommodate the timer race. The new contract belongs to `test-verification`; `integration-test-runtime` owns CLI subprocess execution/cleanup, not this in-process scheduling seam.

## Goals / Non-Goals

**Goals:**

- Establish `read -> first call -> scan 1 -> scan 2 -> second call` by explicit causal completion, not CPU speed.
- Exercise the real sweep and board queue while preserving every assertion in the named case.
- Keep the scheduling addition narrow, portable and compatible with existing injected callers.

**Non-Goals:**

- No generic scheduler framework, virtual clock, new board-worker barrier, configurable production sweep mode or conversion of unrelated tests.
- No runtime correction to `Control`, REPL delivery or cold-fill rules. Any discovered business defect requires a separate scope decision.
- No global test watchdog or rewrite of existing daemon shutdown policy.

## Decisions

### D1. Add one scheduling seam, not a test-specific warm implementation

Use a private initialization configuration carrying the existing interval plus either periodic scheduling or a bounded step receiver. Keep `State.warming` as `Option<Duration>`: move the receiver into the sweep task, not the shared `Arc<State>`. This avoids mixing single-consumer scheduling ownership with request-side state and leaves the current request checks/budget expression intact.

Extract the current `bench`/`warm_bench` operation once and invoke it from both drivers. The periodic driver retains the exact `sleep(interval) -> attempt -> repeat` sequence; do not switch to an immediately firing interval or change missed-tick behavior.

Existing `serve`, `serve_with`, `serve_control_with` and `serve_control_warming_with` signatures and behavior remain intact. Add one exported injection entry point, provisionally `serve_control_warming_steps_with`, with the same five injected inputs, the nominal interval and the step receiver. The nominal interval still determines the cold-fill wait; it does not start an automatic timer in step mode. No new dependency, Cargo feature or OS-specific branch is needed.

The seam is additive library API surface, although it is used by integration tests. Integration tests compile the library without its unit-test `cfg(test)`, so hiding the seam only under that cfg would not work. This is a justified production-source edit, not a claim of a tests-only diff. Keep scheduling types private and use existing channel types at the boundary rather than publishing a generic scheduler trait.

### D2. Acknowledge an attempted scan, not delivery

Use the existing Tokio bounded channel facility, with a fixture capacity of one. Each request carries a one-shot completion sender; the fixture submits one step and awaits it before issuing the next. The driver runs one shared scan attempt and sends completion only after it returns.

An enumeration failure remains best effort: the attempt finishes without warm work, just as in the periodic loop. The acknowledgement means the attempt completed, not that enumeration or delivery succeeded. Board/bench observations establish those outcomes separately.

No acknowledgement is sent while cache fill is pending. A script warm-up may still be executing after acknowledgement because the production scan only enqueues it. Do not change production warming into an awaited delivery to strengthen the test API.

For the converted case, await each of the two scan acknowledgements, then make the existing second `device.run` call. Its completion is the same-session FIFO barrier for previously enqueued effects. Evaluate the later-sweep delivery/read-count assertions after this call completes; retain the first call's assertions before the steps. Counts alone cannot prove that no redundant warm-up was enqueued when an identical digest would suppress its delivery, so retain the existing `Control` no-enqueue unit coverage rather than claiming stronger coverage from this integration case.

### D3. Bounded fixture operations and owned driver lifetime

Add the step helper next to existing daemon setup in `tests/common/mod.rs`, reusing the common endpoint/log/claim assembly. Keep existing fixture signatures working. The helper's submission and acknowledgement share one finite operation deadline (the existing five-second focused wait scale); do not reset it between send and receive. Channel closure and timeout produce labelled test failures, never retries or successful coverage. Bound the converted case's read and call completion waits as well, so the subsequent queue observation cannot hang.

When the source closes, the step driver drains already accepted requests and then exits, without creating a final tick or falling back to periodic scheduling. Dropping an individual acknowledgement receiver does not change the accepted scan's business behavior; it only prevents a completion observation.

At checked daemon shutdown, cancel and observe the sweep driver's termination, releasing its receiver and pending acknowledgement senders. Cancellation of an unfinished scan does not send a successful acknowledgement. Keep the surrounding stop/drain/control-shutdown ordering intact; no new blocking board-worker join is introduced. Focused driver regressions use finite waits and release their fake-board gates on every path, including a failed assertion, a timed-out wait or an unwinding panic, so a failure cannot strand the session worker holding the gate; the fixture does that with an owner whose drop releases the gate rather than with release-only-at-the-end sequencing.

### D4. Preserve the existing business case and periodic coverage

Convert only `a_sweep_after_a_call_leaves_the_digest_alone`:

1. Start warming-enabled step scheduling with the same nominal 200 ms interval; no step is requested during setup, read or first call.
2. Read the package and retain the zero-delivery assertion.
3. Complete the first call and retain `injected: true` and exact script-byte assertions.
4. Request and await two scans, then complete the existing second call as the board-queue barrier.
5. Retain `gets == 1`, exactly one delivered script, second `injected: false`, unchanged script bytes and checked `finish`.

Remove the now-unused `SLOW` timer premise; express the nominal interval without an assertion that requests must beat it. Do not create a new timing threshold or sleep in the converted ordering path.

Existing before-first-call warming, replug, request-triggered warm and `serve_channel` cases keep their periodic fixtures, so the change does not replace all timer coverage with manual steps. Other `NEVER` cases are read for compatibility but are not converted here.

Add focused scheduling regressions using existing fake backends/gates: exact step count, acknowledgement withheld during a gated package fill, acknowledgement possible while an enqueued script is still gated, enumeration failure, closed/missing acknowledgement failure, idle/source-closed shutdown, and request-triggered warming plus the cold request's refusal rule under step scheduling. These can be concise table rows where the fixture is shared; do not proliferate one test function per assertion.

The driver regressions start their fixture with a nominal interval shorter than their quiet window, so a driver that wrongly kept the periodic timer would sweep several times inside that window and fail the count assertions. The converted case keeps the 200 ms nominal interval because it asserts ordering, not the absence of a timer; a leaked periodic sweep there is the driver regressions' responsibility. Distinguishing the cold request's configured budget from warming being off is not executable in a step fixture: both paths refuse an unfilled board with the same kind and message, so the budget value stays code-reviewed rather than claimed as executed.

### D5. Rejected alternatives

| Alternative | Assessment |
| --- | --- |
| Increase `SLOW`, retry or serialize CI tests | Moves the race or masks it; no causal guarantee, and larger intervals slow the tail of this case. |
| Disable warming or replace the case with a direct `Control` unit test | Loses enabled request-path/real-sweep coverage; unit no-enqueue coverage already exists. |
| Pause Tokio time around this case | Wall-clock timers can be isolated per runtime, so the earlier claim of a process-global clock effect was too broad. However, this case shares its runtime with another subcase, mixes real IPC and blocking workers, and paused time can auto-advance while external work waits. It is not a minimal substitute for an acknowledged scan boundary here. |
| Gate only the fake board/REPL or hide its REPL interface | Can block the same queue the call needs or alter the board's visibility; does not cleanly control sweep scheduling while preserving the fixture. |
| Send unacknowledged ticks and poll enumeration counts | Retains a second race: enumeration begins before fill/enqueue and board effects finish. |
| Store the step receiver in shared `State` or publish a scheduler trait | Unnecessary ownership/synchronization or public abstraction for one existing task. |

## Risks / Trade-offs

- [Additional injected library entry point] -> Keep only one additive seam, private scheduling configuration and existing channel types; no product control surface.
- [Periodic semantics accidentally change during extraction] -> Preserve sleep-before-first-scan and sleep-after-completed-attempt ordering; run existing periodic suites unchanged.
- [Scan acknowledgement mistaken for delivery] -> Document the distinction in minimal public rustdoc and design; gate-based regression plus the subsequent same-session call establish it.
- [Test succeeds with weakened assertions] -> Review the preserved assertions listed in D4 and retain existing no-enqueue unit coverage.
- [A fixture failure strands a gated session worker] -> Hold gates in an owner that releases on drop, so a failed assertion, an expired wait or an unwinding panic frees the worker before teardown.
- [Broader assurance work slips into this fix] -> Source boundary is `server.rs`, its `lib.rs` export, the directly affected shared fixture and `serve_control.rs` tests, plus `doc/testing.md` and planning artifacts. No other runtime/test cleanup is approved.
- [Native host unavailable] -> Required Windows/Linux checks remain incomplete; neither a CI retry nor target compilation substitutes for them. macOS stays supported with supplementary native execution reported honestly.

## Migration Plan

No configuration, data, protocol or user-command migration is required. Implement the additive seam and its regressions, convert the named case, then run native verification. The AGENTS.md MR remains separate and this planning request does not authorize commit, push or MR changes.

For acceptance, run the focused `serve_control` case and scheduling regressions, then unchanged `serve_control`, `serve_channel` and daemon unit coverage on native Windows and Linux. Repeat the affected case 30 times on each required host as supplementary stress evidence, not the proof of ordering. Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo doc --workspace --no-deps --document-private-items` on both hosts. macOS is supplementary for this assurance scope, not a download-assurance change.

Rollback removes the additive seam and restores the former test scheduling together; it requires no data repair. Such a rollback also restores the known timing risk and must not be represented as fixing it.
