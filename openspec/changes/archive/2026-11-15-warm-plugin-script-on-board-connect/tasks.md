# Tasks: warm a board's script before the first call

Every task is one commit-sized step with one runnable check. A task is done when its `Verify` line
exits `0`. The order is deliberate: the delivery-only REPL entry point exists before the session can
enqueue a warm turn, and the session can warm before any server path asks it to. No task changes a
contract, the CLI, the board protocol or the canonical package fixture.

## 1. Warming under the call path

- [x] 1.1 Add the delivery-only REPL exchange. In `crates/daemon/src/repl.rs`, beside `call`, add an
  entry point that sends only the script between `Ctrl-A` and `Ctrl-D`, reads the one reply inside the
  same budget, and reports the same classification `call` reports for its delivery half: a clean
  delivery (empty stderr, inside the budget), a raised delivery carrying its stderr, `Expired`, and
  the existing offline/delimiter-loss failure. It must send no `<FUNCTION>()` and no function name.
  Share the framing, the budget arithmetic (5 s from the first byte written to the last delimiter, with
  the 1 s bounds entering and leaving raw mode) and the reply splitting with `call` rather than
  duplicating them; keep the module comment true. Add unit cases: the bytes reach the board alone; a
  clean reply is a delivery; a raised script reports its traceback; an expired delivery is `Expired`
  whatever the drain holds; a lost delimiter pair is the offline failure. Every `ReplBackend`
  implementor must compile here: the `FakeRepl` in `crates/daemon/src/control.rs` and the scripted
  fake in `crates/daemon/tests/serve_control.rs`, which the lib tests never build.
  Verify: `cargo test -p hand-daemon --lib repl && cargo test -p hand-daemon --test serve_control --no-run`
  OUTPUT: exit 0 - `ReplBackend::deliver(script, budget)` beside `call` over one `envelope`, one
  `run_bytes` framing and `CALL_BUDGET`; five new `repl` cases pass (`a_warm_up_writes_only_the_script`,
  `a_clean_reply_is_a_delivery`, `a_raised_script_reports_its_traceback`,
  `an_expired_warm_up_is_expired_whatever_the_drain_holds`, `a_warm_up_that_loses_a_delimiter_is_offline`)
  and `serve_control` builds (`--no-run` exit 0).

- [x] 1.2 Make the session able to warm a board. In `crates/daemon/src/control.rs`, add a warm turn -
  no reply channel, because nobody asked - carrying the source and the REPL port, plus
  `Control::warm(hw_id, control_port, repl_port, source)` that enqueues it. The turn reuses the call's
  source resolution (`CallScript::Local` bytes or the board's package through `board_script`), the
  same `held_repl` lookup and the same digest rule: record the digest when the delivery answered
  inside the budget with an empty stderr, leave it unset when the delivery raised, expired or lost its
  delimiters, and drop only the REPL handle in the last case. A warm-up's control failure must not end
  the session. Give `Session` a once-per-session flag that the first warm-up this trigger enqueues
  flips, and treat a session a call already used as already warmed; `Control::warm` returns nothing on
  failure. Add unit cases with the scripted REPL: warm then call answers `injected: false`; a warm
  whose script raises leaves no digest and the next call raises; a warm that expires leaves the session
  alive and the next call delivers again; a board-source warm reads the package over the control
  handle; the flag keeps a second warm from being enqueued; a call that delivered first then a warm
  request makes no second delivery and the next call reports `injected: false`; a warm whose exchange
  loses its delimiters drops only the REPL handle, so the next call opens a fresh one and delivers
  again.
  Verify: `cargo test -p hand-daemon --lib control`
  OUTPUT: exit 0 - `Turn::Warm`, `Control::warm`, `Control::warm_published`, `Session::warmed` and
  `warm_turn`; eleven cases pass (`control_warm_makes_the_next_call_report_no_injection`,
  `..._that_raises_records_no_digest`, `..._that_expires_keeps_the_session`,
  `..._reads_the_board_copy_over_the_control_handle`, `..._runs_once_per_session`,
  `..._after_a_call_enqueues_nothing`, `..._that_loses_its_delimiters_drops_only_the_repl`,
  `control_publish_warm_leaves_the_identification_trigger_its_cap`,
  `control_publish_and_identification_warm_of_the_same_bytes_deliver_once`,
  `control_warm_needed_reports_the_cap_without_spending_it`,
  `control_warm_needed_follows_the_enumerated_port`), 45 passed.

- [x] 1.3 Trigger warming from the daemon. In `crates/daemon/src/server.rs`, add a background sweep that
  runs at an `Option<Duration>` given to `serve_inner` beside `background` (production passes
  `Some(POLL_INTERVAL)`, the existing tests pass `None`, which enables neither the sweep nor the
  request-triggered warms), enumerates through `Control::bench()` and asks `Control::warm` for every
  board whose snapshot reported both a control and a REPL port, and consult the session's cap before
  resolving anything, so an already warmed board costs no host configuration read per second. Warm on
  demand from the one request that reads the bench for its own work and is not itself a read of a
  board's files: `device_status`. `device_run` does not (its turn is the delivery), neither does
  `device_list` (discovery carries no REPL port), and `device_read` must stay a pure read - remove any
  warming from it, because `hand plugin info` is one and its requirement says the script is never
  executed.
  `device_provision` has its own trigger instead: when its write, read-back and comparison agreed,
  enqueue one warm carrying that package's script section - the `plugin_package::inspect` table's
  script entry over the bytes just compared - *before* the answer is produced and without awaiting it,
  so the answer's three members and the provision latency do not change while a following call is
  still ordered behind the warm. Failures stay silent: no error kind, no status member, no retry.
  Verify: `cargo build --workspace && cargo test -p hand-daemon --lib`
  OUTPUT: exit 0 - `serve_inner(..., warming: Option<Duration>)`, `warm_sweep` over `Control::bench()`,
  `warm_bench` requiring both maps and consulting the session cap first, `warm_source` local-first,
  `device_status` warming and
  `device_provision` warming its compared section before the answer; `device_run` and `device_list` do
  not; `cargo build --workspace` exits 0 and the `hand-daemon` lib suite runs 303 tests, 0 failed
  (the earlier `--lib server` filter matched none, so this line replaced it).

- [x] 1.4 Follow the new behaviour in `crates/daemon/tests/serve_control.rs`. Make its harness
  (`crates/daemon/tests/common/mod.rs`) take the warming option, defaulting to `None` so the existing
  scripted suites keep every assertion they make, `injected: true` included. Add cases: a
  sweep warms the board, and the first `device.run` answers `injected: false` with the function's state
  intact; a `device.list` warms nothing; a `device.provision` warms the bytes it compared and the next
  call is `injected: false` both from the local document and, with the binding moved aside, from the
  board copy; a board that disappears from the bench answer loses its session at the next sweep and the
  board that returns is warmed again in a new session, so its first call is `injected: false`; a call
  that delivered and then a sweep leaves the digest alone, so the next call still reports
  `injected: false`; a warm
  whose script raises leaves the next call to report the raise; a warm-up whose board copy answers
  `path-unknown` and one whose control read fails leave the next request to answer by its own rule; a
  control-only board is enqueued nothing, so its control handle records no `fs.get` for the package;
  the sweep's own failure (a bench error) changes no request's answer.
  Verify: `cargo test -p hand-daemon --test serve_control`
  OUTPUT: exit 0 - `common::start_daemon_control_warming` with `None` as every existing helper's
  default; ten new cases pass (`a_sweep_warms_the_board_before_the_first_call`,
  `device_list_warms_nothing_while_a_status_does`, `device_provision_warms_the_bytes_it_compared`,
  `a_sweep_forgets_an_absent_board_and_warms_the_returning_one`,
  `a_sweep_after_a_call_leaves_the_digest_alone`,
  `a_warm_up_that_raises_leaves_the_next_call_to_report_it`,
  `a_warm_up_with_no_board_package_leaves_the_call_to_report_it`,
  `a_warm_ups_failed_control_read_leaves_the_session_for_the_next_request`,
  `a_control_only_board_is_enqueued_no_warm_up`, `a_failed_sweep_changes_no_request_answer`); the
  review round then added `device_read_warms_nothing`,
  `a_provision_to_a_control_only_board_warms_nothing`, `a_warm_delivery_output_is_discarded`,
  `a_call_behind_a_slow_warm_up_keeps_its_budget` and `the_provision_answer_does_not_wait_for_the_warm_up`;
  `test result: ok. 68 passed`.

## 2. Documentation

- [x] 2.1 Say what the daemon now does when it meets a board. `README.md` gains the one paragraph a
  reader needs: a board the daemon has identified is warmed once per session, so the first `hand call`
  reports `injected: false`; a publish warms the bytes it wrote; a warm-up is best effort and the next
  call reports what it finds. `doc/design.md` gains the same facts where it already describes the
  control session, the REPL handle and the digest, including the two triggers, the once-per-session
  rule, the held REPL port and the sweep's role in forgetting an absent board. Neither document may
  claim a new request, answer member or error kind.
  Verify: `rg -q 'warm' README.md && rg -q 'warm' doc/design.md && ! rg -n 'device\.warm' README.md doc/design.md`
  OUTPUT: exit 0 - `README.md` gains one bullet in "Board control sessions"; `doc/design.md` gains the
  triggers, the two-port rule, once per session, the budget, the held port, the silent failures and the
  sweep; `rg -c 'warm'` is 1 in each and neither names `device.warm`.

## 3. Invariants

- [x] 3.1 The change stays inside its boundary: no new error kind, no new IPC method, no contract
  change, and the canonical package untouched.
  Verify: `test $(rg -n '^    [A-Z][A-Za-z]+,$' crates/contracts/src/error.rs | wc -l) -eq 16 && test $(rg -c 'pub const METHOD_DEVICE_' crates/contracts/src/lib.rs) -eq 5 && git diff --quiet HEAD -- crates/contracts crates/hand openspec/fixtures`
  OUTPUT: exit 0 - 16 error kinds, 5 `METHOD_DEVICE_` constants, and
  `git diff --quiet HEAD -- crates/contracts crates/hand openspec/fixtures` exits 0.

- [x] 3.2 The specs still parse and the change still holds together.
  Verify: `openspec validate warm-plugin-script-on-board-connect --strict && openspec validate --all --strict`
  OUTPUT: exit 0 - `Change 'warm-plugin-script-on-board-connect' is valid`; `Totals: 8 passed,
  0 failed (8 items)`.

## 4. Whole-workspace gates

- [x] 4.1 Formatting, lints, every test binary and the rustdoc build pass together. The plain
  `cargo test` on a host with a board attached still fails only the pre-existing
  `device_setup::no_port_reports_the_board_and_the_published_path`, so the chain runs in the
  hardware-free mount namespace.
  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo doc --workspace --no-deps --document-private-items'`
  OUTPUT: exit 0 - fmt, clippy `-D warnings`, all 34 test binaries and rustdoc in the hardware-free
  namespace; `hand-daemon` lib 303 passed, `serve_control` 68 passed, no warning.

- [x] 4.2 The one thing only a board can show. Against the attached board `05B8FFD649769855`
  (`/dev/ttyACM0` = interface 0, `/dev/ttyACM1` = interface 2): (i) start the daemon with the board
  attached, let the sweep identify it, and record that the first `hand call step --json` answers
  `injected: false` with the counter continuing; (ii) `hand daemon stop`, then identify again without a
  call and record the same `injected: false`; (iii) change the local script, run `hand device setup`,
  and record that the first call answers `injected: false`, then move the binding aside and record that
  the first call from the board copy also answers `injected: false`; (iv) install a script that raises
  at import, run `hand device setup` and record that it still succeeds and that the next call reports
  the raise; (v) restore the canonical package and record a byte-identical read-back. Keep every
  command's stdout and stderr under `/tmp/team/warm-board/out/`, named `<step>.out` and `<step>.err`,
  with a `transcript.log` line pair (`$ command`, `exit N`) per run plus the raw `fstool list`,
  `git status --short` and held-descriptor files: `01-first-call.out`, `02-restart-first-call.out`,
  `03-setup-local-first-call.out`, `04-setup-board-first-call.out`, `04b-plugin-info.out`,
  `05-raise-next-call.err`, `06-readback.bin`, `06-fstool-list.out`, `06-git-status.out`,
  `07-held-ports.out`. The reconnect case is covered by 1.4's integration test, so this run unplugs
  nothing. The lead runs this before Gate 3; the coder does not need a board.
  Verify: `test -s /tmp/team/warm-board/out/01-first-call.out && test -s /tmp/team/warm-board/out/02-restart-first-call.out && test -s /tmp/team/warm-board/out/03-setup-local-first-call.out && test -s /tmp/team/warm-board/out/04-setup-board-first-call.out && test -s /tmp/team/warm-board/out/04b-plugin-info.out && test -s /tmp/team/warm-board/out/05-raise-next-call.err && test -s /tmp/team/warm-board/out/06-readback.bin && test -s /tmp/team/warm-board/out/06-fstool-list.out && test -s /tmp/team/warm-board/out/06-git-status.out && test -s /tmp/team/warm-board/out/07-held-ports.out && test $(grep -c '^exit ' /tmp/team/warm-board/transcript.log) -eq 24`
  OUTPUT: exit 0 - on the reviewed tree (`out/06-git-status.out` = 9 entries, HEAD `ac7b00d`; last
  source write 15:39:08, binary rebuilt 15:40:37, run at 15:42) with `transcript.log` holding 24 `$ command` lines and 24 matching `exit N`
  lines, 49 raw files in `out/`: `01-first-call`
  prints `('v1', 1)` with `injected: false` after the sweep alone, `02-restart-first-call` the same
  after a restart whose only preceding command was a `device.status` reading, `03-setup-local-first-call`
  and `04-setup-board-first-call` print `('v2', 1)`/`('v2', 2)` with `injected: false` (the second from
  the board copy), `04b-plugin-info` shows the pure `device.read` path still working, `05-setup-raise`
  succeeds on a script that raises at import while `05-raise-next-call` reports it as `config-invalid`,
  `06-readback.bin` carries `fstool`'s `239 bytes` line whose payload is byte-identical to the canonical
  fixture, and `07-held-ports.out` shows the daemon holding `/dev/ttyACM0` and `/dev/ttyACM1`.
  Transcript: `/tmp/team/warm-board-acceptance.md`.
