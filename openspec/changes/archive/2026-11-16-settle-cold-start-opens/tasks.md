# Tasks — settle-cold-start-opens

## 1. The wait

- [x] 1.1 The fake backend can hold an open in flight:
  `crates/daemon/src/channel/serial.rs`'s test-only module gains `hold_open()` and
  `release_open()` on `FakeDevice`; `hold_open()` makes the factory block inside
  `SerialBackendFactory::open` until `release_open()` is called. The existing
  `open_calls()` counter already increments before the block, which is how a test
  observes that a worker is inside an open. Test-only code; production has no gate
  concept.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon
  channel::manager'` still exits 0 with the manager suite's counts unchanged.

  OUTPUT: `channel::manager` 63 passed; 0 failed; 282 filtered out (57 pre-change tests plus
  task 1.2's six; the baseline on the clean tree was 57 passed). Ordering note: the workspace
  denies warnings, so an unused helper could not compile alone - 1.1's gate was compiled and
  run with 1.2's cases that use it, and the red run of 1.2 was taken with 1.1 and 1.2 in place
  and no wait yet. `hold_open()` parks the factory on the existing condvar after `open_calls`
  and the settings are recorded and before `fail_open` is honoured, so the counter is a real
  "worker is inside the open" signal; the module doc names the gate.

- [x] 1.2 The cases reproduce and guard the behaviour, run through the production event
  loop. They live in `crates/daemon/src/channel/manager.rs`'s test module, start the
  manager with `spawn_background(POLL_INTERVAL)` - so the background drain, not the
  test, owns the event receiver - and never call `settle`:

  - `cold_start_waits_for_the_first_opens_and_lists_capturing`: hold all four ports,
    run `list` concurrently, wait until every port's `open_calls()` is at least one,
    assert the list future is still pending, release the gate, and assert the list
    returns four `capturing` rows.
  - `an_open_that_never_answers_returns_offline_within_the_bound`: hold the gate and a
    list call; assert it is still pending while the attempts are in flight and that it
    returns `offline` rows within the bound plus slack, without the gate ever moving.
  - `a_failed_open_is_not_masked_by_the_wait`: the same gated skeleton with the ports'
    opens set to fail with a distinctive message - start `list`, wait until every port
    has an attempted open, assert the list is still pending, release the gate, then
    assert the list's rows are `offline`, that the daemon's status rows carry that
    detail (a `channel.list` row has no detail member), and that it answered well before
    the bound.
  - `a_steady_state_reconciliation_adds_no_wait`: bind with open ports, wait for
    `capturing`, then assert two further `list` calls add no open attempt and return
    promptly.

  Plus two guards: `release_recovery_does_not_wait_for_opens` (a lease released while
  the recovery ports are gated: `release` answers before the bound) and
  `a_read_does_not_wait_for_an_open_in_flight` (a gated cold start: `read` answers
  promptly with empty history while `list` would wait), which is the shared no-wait
  entry point that attach and lend also use.

  Verify: the six named cases exist and exit 0 once 1.3 lands; on the unfixed tree
  `cargo test -p hand-daemon --lib cold_start_waits_for_the_first_opens` and
  `cargo test -p hand-daemon --lib an_open_that_never_answers` and
  `cargo test -p hand-daemon --lib a_failed_open_is_not_masked` fail with the reason the
  change removes (the list returns while the attempt is still in flight), while the
  three guards - steady state, release recovery, read - stay green before and after.
  Paste the red run and the green run.

  OUTPUT: six cases, each run with `cargo test -p hand-daemon --lib <case>` inside the
  namespace. On the unfixed manager (1.1 + 1.2 only): `cold_start_waits_for_the_first_opens`
  exit 101, `an_open_that_never_answers` exit 101, `a_failed_open_is_not_masked` exit 101 -
  each panicking on the assertion that the list must wait while the four opens sit in the gate
  - while the three guards pass (`a_steady_state_reconciliation_adds_no_wait` 1 passed,
  `release_recovery_does_not_wait_for_opens` 1 passed,
  `a_read_does_not_wait_for_an_open_in_flight` 1 passed). Full log
  `/tmp/team/settle-open-red.log`. New harness helpers `hold_opens`, `release_opens`,
  `wait_for_open_attempts` (waits until every port's `open_calls()` is at least one) and
  `wait_until`; every case starts `spawn_background(POLL_INTERVAL)` and none calls
  `settle`. The guard's contrast assertion was dropped after it made the read case red on the
  unfixed tree - case one owns that assertion.

- [x] 1.3 The wait itself, in `crates/daemon/src/channel/manager.rs`: one
  `OPEN_SETTLE` constant of 300 ms; a `Notify` on the manager raised from `apply()`
  when a slot's outcome lands; `reconcile()` waits after applying a snapshot until no
  slot of the bound lifecycle has `pending_open`, arming the notification before each
  check and never holding the state lock across the await; an internal recovery entry
  point that skips the wait, used by `release` and `release_owner` (and by the paths
  D2 names: `read`, `attach`, `lend`, the poll). The state lock must be released before
  waiting and so must the reconciliation lock, so a release or another command is never
  queued behind a wait; snapshot application stays serialized because only the
  observation waits.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon
  channel::manager'` exits 0 with exactly the pre-change tests plus the six new ones
  passing; the three red cases of 1.2 - cold start, never-answering open and failed
  open - are green.

  OUTPUT: suite exit 0 - `running 63 tests`, `63 passed; 0 failed; 282 filtered out`. The
  three red cases green: cold start 0.06 s, failed open 0.06 s (the failure ends the wait),
  never-answering 0.30 s (exactly one bound). `OPEN_SETTLE` is 300 ms; `reconcile()` splits into
  `reconcile_snapshot()` (reconciliation and state locks for the snapshot only) and
  `settle_open_attempts()` (one deadline, `notified()` enabled before the state lock, re-check,
  `timeout`, no lock across the await); `open_outcomes: Notify` fires only when a pass clears a
  slot that *was* `pending_open`, after the state lock is dropped. `reconcile_without_wait()` is
  used by `read`, `attach`, `lend`, `release`, `release_owner` and the poll; `channels()`,
  `list()` and `send()` wait. Logs `/tmp/team/settle-open-green.log` and
  `/tmp/team/settle-open-green-suite.log`.

- [x] 1.4 No flakiness: the six new cases run repeatedly from one built test binary -
  `for run in $(seq 40); do ...` - with every run green.

  Verify: paste the loop's tail showing 40/40 green.

  OUTPUT: one built binary, six cases, 40 runs: `run 36: 6/6 green` ... `run 40: 6/6 green`,
  `green=40/40`. Full log `/tmp/team/settle-open-repeat.log`.

- [x] 1.5 Prose: the manager's module documentation says which commands' reconciliation
  waits and what the bound is; `doc/design.md` §2's channel reconciliation bullet
  records the same. No behavioural claim beyond D2, D3, D5 and D6.

  Verify: `rg -n '300|open attempt|pending' doc/design.md` and the module doc show the
  sentence; `cargo doc --workspace --no-deps --document-private-items` exits 0 with no
  warning.

  OUTPUT: `doc/design.md:62` now carries "A reconciliation whose answer carries channel state -
  the rows `channel ls` reports and `channel send`'s refusal of a channel that is not
  `capturing` - waits before answering until the bound lifecycle's open attempts in flight have
  settled, bounded at 300 ms, so a cold start reports `capturing` instead of the race it loses; a
  failed open ends that wait at once and keeps its reason, and a reconciliation that finds
  nothing in flight waits for nothing." The manager's module doc (line 50) says the same.
  `cargo doc --workspace --no-deps --document-private-items` exit 0 with zero warning lines; the
  first build failed on `rustdoc::private-intra-doc-links` for a link to the private
  `OPEN_SETTLE`, and the prose now names it without linking.

- [x] 1.6 Documentation the reviewers asked for: `reconcile`'s first rustdoc line stops
  saying "the opens it left in flight" (the wait keys on the lifecycle's pending slots,
  not one pass's dispatches); `channels()`, `list()` and `send()` each gain one sentence
  naming the up-to-300 ms wait; design D2 records that the wait precedes those commands'
  own checks, so a `send` refused as lent or unknown can be delayed by it, and D5 records
  that a worker which never answers taxes state-reporting commands one bound per call
  until a later attempt settles.

  Verify: `cargo doc --workspace --no-deps --document-private-items` exits 0 with no
  warning, and the three command docs plus the `reconcile` summary line say it.

  OUTPUT: doc exit 0, zero warning lines. `reconcile`'s summary now reads "Run one full
  reconciliation, then wait for the bound lifecycle's pending opens", and its paragraph names the
  slots, not one pass's dispatches, plus the ordering: "The wait precedes those commands' own
  checks, so a `send` that will be refused as lent or unknown pays it too". `channels()`
  (`:697`), `list()` (`:724`) and `send()` (`:805`) each carry the one-sentence bound, `send`'s
  saying the wait precedes the checks below. `doc/design.md:62` narrowed to "`channel send`
  before its own channel checks". Log `/tmp/team/settle-open-fix-doc.log`.

- [x] 1.7 `channel.send` gets its own witnesses: with the cold-start opens gated, a `send`
  on a gated port is still pending once every port reports an attempted open (it waits like
  `list`), and after the gate opens it writes and reports the bytes sent; and with one
  lease active and another port's open in flight, a `send` naming the lent channel answers
  `channel-lent` within the bound.

  Verify: both cases named and `cargo test -p hand-daemon --lib send` exits 0 (the new ones
  plus the existing send cases).

  OUTPUT: `cargo test -p hand-daemon --lib send` exit 0 - `running 8 tests`, including
  `a_send_waits_for_the_cold_start_opens_and_then_writes` (pending while the four opens sit in the
  gate; after release `sent: 5` and the fake port recorded exactly `b"hello"`) and
  `a_send_naming_a_lent_channel_pays_the_wait_before_its_check` (elapsed within
  `OPEN_SETTLE - NO_WAIT_MARGIN ..= OPEN_SETTLE + 200 ms`, no write recorded on the lent port).
  Witness strength: a temporary local mutation pointing `send` back at the no-wait entry point
  fails both cases (exit 101, "a send waits for the opens in flight before it checks the channel"
  and "a send must pay the wait before its own check: 47.493µs"), reverted and diff-verified.
  Log `/tmp/team/settle-open-fix-send.log`.

- [x] 1.8 `channel.attach` and `channel.lend` are driven while an open is in flight, so the
  no-wait rule has witnesses of its own: with one channel lent and another channel's open
  gated, `attach` on the lent channel and `lend` naming it each answer `channel-lent` well
  before the bound (the door the verifier found open: moving either back to `reconcile()`
  would fail these).

  Verify: both cases named and green; their elapsed assertions are inside the bound.

  OUTPUT: both cases exit 0 - `an_attach_to_a_lent_channel_does_not_wait_for_another_channels_open`
  and `a_lend_naming_a_lent_channel_does_not_wait_for_another_channels_open`, each answering
  `channel-lent` in under the 100 ms no-wait margin while a different channel's open is gated; the
  shared helper leases a group whose own workers answered their closes first, so the close-ack rule
  is respected. Witness strength: the same temporary mutation moving `attach` and `lend` back to
  `reconcile()` fails both (`300.760026ms` and `301.116221ms`, the full bound, because the gated
  open never answers), reverted and diff-verified. Log `/tmp/team/settle-open-fix-nowait.log`.

- [x] 1.9 Test-margin hardening: the failed-open case clocks its "well before the bound"
  assertion from the gate release rather than from before the observation sleep; the
  steady-state and read cases assert "no wait" against a documented threshold well under
  the bound rather than against the bound itself, each with a comment saying why the margin
  is what it is. No behaviour changes.

  Verify: the six cases plus 1.7's and 1.8's new ones run 40 times from one built binary,
  all green.

  OUTPUT: the failed-open case now clocks from `Instant::now()` immediately before
  `release_opens()`; `NO_WAIT_MARGIN` is 100 ms, documented as a third of the bound, and the
  steady-state, read and release guards assert against it with comments. Ten new cases, 40 runs
  from one built binary: `run 37: 10/10 green` ... `run 40: 10/10 green`, `green=40/40`. Log
  `/tmp/team/settle-open-fix-repeat.log`.

- [x] 1.10 The verifier's round-2 residue: the manager module doc (`manager.rs:50-53`)
  still narrows the waiting answers to `send`'s non-`capturing` refusal; it shall say every
  `send` waits, before its own channel checks, as the delta, D2 and `reconcile`'s doc
  already do. The new send scenario's `channel-not-found` branch gets its witness: with an
  open gated, a `send` naming a channel that resolves to nothing answers
  `channel-not-found` within the bound. And the mutation evidence quoted for tasks 1.7 and
  1.8 (the two temporary reversions and their exit-101 output) shall be written to the log
  files those tasks cite, so a claim and its evidence are in the same place.

  Verify: the new case named and green; `cargo test -p hand-daemon --lib send` exit 0; the
  mutation logs exist under `/tmp/team/` and hold the failing output they are cited for.

  OUTPUT: `cargo test -p hand-daemon --lib send` exit 0 - `running 9 tests`, including
  `a_send_naming_an_unknown_channel_pays_the_wait_before_its_check` (`serial:9` with the opens gated:
  `channel-not-found` after the bound); manager suite 68 passed. The module doc now reads "and every
  [`ChannelManager::send`], before its own channel checks", matching the delta, D2, `doc/design.md:62`
  and `reconcile`'s doc. The mutation runs are appended to the cited logs -
  `/tmp/team/settle-open-fix-send.log` holds `send` reverted to the no-wait entry point (three cases
  exit 101, the unknown-channel one at `300.391µs`) and `/tmp/team/settle-open-fix-nowait.log` holds
  `attach`/`lend` reverted to `reconcile()` (`300.545122ms` and `300.883507ms`, the full bound), each
  reverted and `diff -q`-verified. Chain re-run: fmt exit 0, clippy exit 0 with zero warnings,
  workspace `passed=854 failed=0`, doc exit 0 with zero warnings, manager 68 passed, `openspec
  validate --all --strict` 8/8; eleven new cases 40/40 (`/tmp/team/settle-open-r3-repeat.log`).

## 2. Verification

- [x] 2.1 The whole chain: `cargo fmt --check`, the workspace suite, clippy with
  `-D warnings` and rustdoc inside `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c
  '...'`, then `openspec validate --all --strict`.

  Verify: paste exit codes and counts; `openspec validate --all --strict` ends `8 passed,
  0 failed`.

  OUTPUT: re-run after task 1.10, i.e. this snapshot: `cargo fmt --check` exit 0; clippy
  `--workspace --all-targets -- -D warnings` exit 0 with zero warning/error lines; workspace suite
  exit 0 with `passed=854 failed=0`; `cargo doc --workspace --no-deps
  --document-private-items` exit 0 with zero warning lines; `cargo test -p hand-daemon
  channel::manager` 68 passed; eleven new cases 40/40 from one built binary
  (`/tmp/team/settle-open-r3-repeat.log`); `openspec validate --all --strict` `8 passed, 0 failed`.
  Earlier runs of this task read 849/63 (before the fix rounds), 853/67 (after 1.6-1.9) and
  854/68 (this one); the eleven new cases account for the difference from the 57 manager tests and
  843 workspace tests of the starting tree (the first chain run read 849 because six of the new
  cases were already in).
