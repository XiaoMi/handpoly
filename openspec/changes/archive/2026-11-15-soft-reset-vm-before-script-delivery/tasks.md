## 1. The framing step

- [x] 1.1 `crates/daemon/src/repl.rs`: add `RESET_BOUND` (1 s) beside `ENTER_BOUND`, and a
  `Framed::soft_reset` step that writes one empty `Ctrl-D` and reads until `RAW_PROMPT` inside that
  bound, reporting `ReplError::Offline` with a message naming the soft reset when the prompt does not
  arrive. Call it from `call_turn` only when `script.is_some()`, immediately before the script's
  `run_bytes`, and from `delivery_turn` unconditionally before its `run_bytes`; it must not run
  after either exchange, must not run for a scriptless call, and must not change `enter`/`leave`.
  Update the module doc (`repl.rs:1-28`), the `ReplBackend::call`/`deliver` docs and `Framed`'s
  delivery docs so they state the reset as part of a delivery turn; the scripted fixtures gain the
  doubled `BANNER` a delivery turn now reads, and the existing byte-exact expectations gain the empty
  `Ctrl-D` in its place.
  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon --lib repl'`

  OUTPUT: exit 0 - `46 passed; 0 failed; 271 filtered out` (40 before; 44 after the first round).
  `RESET_BOUND = 1 s` sits
  beside `ENTER_BOUND`; `Framed::soft_reset` writes one `Ctrl-D` and reads `RAW_PROMPT` inside it,
  reporting `ReplError::Offline("no raw REPL prompt after the soft reset within 1000 ms")` on the
  deadline and the transport detail on a closed port. `call_turn` calls it only when `script.is_some()`
  and `delivery_turn` unconditionally, both before their `run_bytes` and neither after an exchange;
  `enter`, `leave` and their bounds are untouched, and the budget still starts at the script's first
  byte. Module, `ReplBackend` and turn docs state the reset; the fixtures gained `reset_banner()` and
  the byte-exact expectations now read `Ctrl-A`, the reset's `Ctrl-D`, the script, `Ctrl-D`, `step()`,
  `Ctrl-D`, `Ctrl-B`, while `a_scriptless_call_writes_only_the_function` still expects no `Ctrl-D`.

- [x] 1.2 `crates/daemon/src/repl.rs` tests: pin the new behaviour byte for byte - a delivery writes the
  empty `Ctrl-D` between the two prompts and before the script; a scriptless call writes none; a
  delivery-only turn writes it too; a reset whose prompt never arrives inside `RESET_BOUND` is
  `ReplError::Offline` (quiet transport after `Ctrl-D`) and sends neither the script nor the call
  expression; and the reset's `Ctrl-D` is not part of any reply.
  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon --lib repl'`

  OUTPUT: exit 0 - 46 passed (40 before) with six new cases in the run:
  `a_delivery_resets_the_vm_before_the_script` (byte-exact through `Ctrl-B`),
  `the_reset_stream_is_not_part_of_any_reply` (a distinctive banner between the prompts reaches
  neither half), `a_delivery_only_turn_resets_the_vm` (a warm-up's bytes are `Ctrl-A`, reset `Ctrl-D`,
  script, `Ctrl-D`, `Ctrl-B`), `a_reset_that_never_answers_is_offline_and_sends_no_script`
  (`Offline` naming the reset, `written == [Ctrl-A, Ctrl-D]`, elapsed within
  `RESET_BOUND .. RESET_BOUND + 500 ms`), `a_late_handshake_leaves_the_exchanges_their_whole_budget`
  (banner at 200 ms, delivery at 250 ms, call at 500 ms, 400 ms budget, both succeeding where a clock
  started at the handshake would have expired), and
  `a_warm_up_whose_reset_never_answers_is_offline_and_sends_no_script`.

- [x] 1.3 `crates/daemon/tests/serve_control.rs`: `FakeRepl` counts the resets its delivery turns would
  take, so the contract D8 states can be seen where the digest decides. Cases: one delivery reports
  exactly one reset; a second call with unchanged bytes reports `injected: false` and adds no reset; a
  warm-up's delivery counts one reset and the call behind it counts none; a scripted reset failure
  (`ReplError::Offline`) fails the call as `channel-offline`, drops the handle and keeps the session
  answering the next request.
  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon --test serve_control'`

  OUTPUT: exit 0 - `78 passed; 0 failed` (74 before), every existing case green. `FakeRepl` counts
  the reset a delivery turn starts with (`ReplState::resets`) and can fail the next one
  (`ReplBoard::fail_next_reset`) without touching its scripted answers; a failed reset returns before
  the script or the function is recorded. New: `device_call_resets_the_vm_for_its_delivery` (one
  delivery, one reset), `device_call_a_digest_hit_resets_nothing` (`injected: false`, `resets` still 1,
  one script), `a_warm_up_resets_the_vm_and_the_call_behind_it_does_not`, and
  `device_call_a_lost_reset_drops_the_handle_and_keeps_the_session` (`channel-offline` naming the
  reset, no script and no function sent, `drops == 1`, the next call `injected: true` on `opens == 2`
  while the control port's `opens == 1`).

- [x] 1.4 `crates/daemon/src/control.rs`: align `run_turn`'s and `warm_turn`'s docs with the new
  delivery contract - a delivery resets the VM first, a skipped one does not, and a reset failure is
  handled as the lost-REPL-port rule already says - without changing the digest logic, the ordering of
  `loaded = None`, or any control-side behaviour.
  Verify: `rg -n 'soft reset' crates/daemon/src/repl.rs crates/daemon/src/control.rs` shows the
  contract in both, and `rg -c 'No soft reset is sent' crates/daemon/src/repl.rs` is 0.

  OUTPUT: exit 0 - `rg` matches in `control.rs` at `:1185` and `:1191` (a delivered warm-up resets
  exactly as a call's does; a digest hit sends no reset and no script; a lost reset is silent) and in
  `repl.rs` at `:15, :42, :161, :168, :183, :190, :398, :717, :895, :923`.
  `rg -c 'No soft reset is sent' crates/daemon/src/repl.rs` prints nothing and exits 1, i.e. 0. The
  `control.rs` diff is doc prose plus the unit-test double: `FakeRepl` now counts a reset for `call`
  with a script and always for `deliver` (`:2117-2221`) and two tests assert it (`:2314-2319`,
  `:2909-2915`); no digest logic, no `loaded = None` ordering and no production control-side
  behaviour changed.

## 2. The documents

- [x] 2.1 `doc/design.md`: rewrite the call paragraph (`:119`) so it states the reset before every
  delivery and its absence on a skipped one, and the budget paragraph so the 5 s covers the exchanges
  while the handshake has its own 1 s; leave the control-link paragraphs alone.
  Verify: `rg -n 'soft reset' doc/design.md` shows the delivery rule and the bound, and
  `cargo doc --workspace --no-deps --document-private-items` builds with no warning.

  OUTPUT: exit 0 - `doc/design.md:119` is rewritten in one line: the call enters the raw mode once
  with `Ctrl-A` and, when a delivery is due, then sends one soft reset - an empty `Ctrl-D` and the raw
  prompt it prints - before the script bytes and their own `Ctrl-D`, while a call that delivers nothing
  sends no `Ctrl-D` at all; entering and leaving are bounded by one second each and the handshake by its
  own one second, with the 5 s budget still measured from the first bytes written. `:118`, the warm
  bullet, gains the two clauses a fix round added: its delivery takes the same reset when one is due
  (a loaded warm-up sends no `Ctrl-D` and no script), and a reset whose prompt never arrives drops the
  REPL handle with its digest while the session and its control port stay. The control-link paragraphs
  are untouched. Rustdoc exits 0 with zero `warning:`/`error:` lines, standalone and inside 4.1
  (`/tmp/team/soft-reset-fix1-4.1.log`).

## 3. The delta spec

- [x] 3.1 `openspec/changes/soft-reset-vm-before-script-delivery/specs/product-plugin/spec.md`: the
  four MODIFIED requirements (the raw REPL's delivery, the shared budget, the warm-up's one delivery,
  the publish's warm-up) restate every current scenario name they keep and replace the ones the rule
  changes; the two ADDED requirements are "a turn that delivers nothing resets nothing" and "the soft
  reset is bounded and its failure belongs to the port". Every requirement body stays under 500
  characters.
  Verify: `openspec validate soft-reset-vm-before-script-delivery --strict` is valid, and the delta
  carries 6 requirements (4 MODIFIED, 2 ADDED) and 20 scenarios.

  OUTPUT: exit 0 - `Change 'soft-reset-vm-before-script-delivery' is valid`. The delta carries
  `### Requirement:` x6 (4 under `## MODIFIED Requirements`: the delivery, the shared budget, the
  delivery without a call, the publish's warm-up; 2 under `## ADDED Requirements`: a turn that
  delivers nothing resets nothing, and the soft reset's bound and failure) and `#### Scenario:` x20,
  with bodies of 450, 484, 379, 487, 333 and 335 characters.

## 4. Verification and evidence

- [x] 4.1 The whole chain, from the repository root, on the attached-board host:
  Verify: `cargo fmt --check && bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo doc --workspace --no-deps --document-private-items'`

  OUTPUT: exit 0, `/tmp/team/soft-reset-fix1-4.1.log` (re-run after the fix round). `cargo fmt
  --check` silent; every suite green with 0 failed - `repl` 46, `serve_control` 78, `call` 15,
  `cli_shape` 9, `device_setup` 18 (including the masked
  `no_port_reports_the_board_and_the_published_path`), the daemon lib 317, control-link 42,
  contracts 70, vectors 50, doc-tests 1; clippy `-D warnings` and rustdoc finished clean and
  `grep -cE '^(warning|error)'` over the log is 0.

- [x] 4.2 Real-board acceptance on `05B8FFD649769855` with an isolated `XDG_CONFIG_HOME` and one
  recorded run under `/tmp/team/soft-reset/`: (i) package A, whose script defines `dead()` and a
  `step()` that calls it, is delivered and `hand call step` succeeds; (ii) package B keeps `step()`
  and drops `dead()`, and the next `hand call step --json` fails as `config-invalid` carrying
  `NameError` for `dead` - the reset wiped A's globals before B landed; the delivery itself
  succeeded and the call is what raised, so that turn's answer is the failure and carries no
  `injected`; (iii) with a script that
  keeps a counter, two consecutive calls print `1` then `2`, both `injected: false` with the board
  warmed first, so no reset followed the second, while a delivery that restarts the counter prints `1`
  with `injected: true`; the literal `true`-then-`false` pair is the integration suite's; (iv) publishing B after A leaves the next call raising `NameError` with
  `injected: false`, which only the warm-up's delivery could have caused; (v) `--json` still reports
  its eight members and no new kind appears; (vi) each call's wall time is recorded and the reset fits
  its 1 s bound.
  Verify: `test $(grep -c '^\$ ' /tmp/team/soft-reset/transcript.log) -eq $(grep -c '^exit ' /tmp/team/soft-reset/transcript.log)`
  and the recorded `out/` files carry the six facts above; `git status --short` in the same run shows
  this change's files only.

  OUTPUT: exit 0 - one recorded run on board `05B8FFD649769855`, 18 `$ command` / 18 `exit N` lines in
  `/tmp/team/soft-reset/transcript.log` and 36 files in `/tmp/team/soft-reset/out/` from the refilled
  run at 18:04 on the post-fix tree, read by `/tmp/team/soft-reset-acceptance.md`: the warmed first call reports `injected: false` and
  `('select', 1)`; the next two report `injected: false` with `('select', 2)` and
  `('dead', 'present')`, so a digest hit resets nothing; a changed script's delivery leaves `step()`
  raising `NameError: name 'dead' isn't defined` and the following call reporting `('dead', 'gone')`
  `injected: false`, so that delivery reset the old binding away; a script that restarts the counter
  prints `('select', 1)` `injected: true`; publishing B and then calling with `source: board` reports
  `('dead', 'gone')` `injected: false`, which only the warm-up's delivery could have caused; every
  answer keeps its eight members and the only failure kind seen is `config-invalid`; each command's
  elapsed time is in the transcript (`exit N (wall N ms)`: calls 9-17 ms, publish 140 ms, all including
  CLI start-up); and
  `out/17-soft-reset-probe.out` measures the handshake at `0.6 ms` against its 1000 ms bound, the board
  answering `OK` + `MPY: soft reboot` + the raw banner. `out/13-git-status.out` is this change's four
  modified files plus the change directory, `out/14-git-log.out` is `b6cb155`, and `out/15`/`out/16`
  show the daemon stopped.

