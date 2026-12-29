# Tasks: replace `plugin run` with `hand call`

Every task is one commit-sized step with one runnable check. A task is done when its `Verify` line
exits `0`. Tasks 1.1 and 1.3 deliberately leave the `hand` binary uncompilable until 2.1 restores it,
so their checks exclude that crate. Tests move rather than vanish: every
assertion `plugin_run` and the `device.run` suite make today is rewritten for the call or replaced by
a stronger one, and no task leaves a `plugin run` spelling behind.

## 1. The call path

- [x] 1.1 Carry the function from the client to the REPL. `DeviceRunParams` gains `function`;
  `DeviceRunResult` gains `function` and `injected`; `METHOD_DEVICE_RUN` keeps its name.
  `device_run` decodes the function, asks the session for it, and answers it beside the facts it
  already reports; `injected` is `true` for now, because every turn still delivers the script. In the
  session, rename `RunScript` to `CallScript`, `RunOutput` to `CallOutput`, `RunFailure` to
  `CallFailure`, `RunSource` to `CallSource` and `Turn::Run` to `Turn::Call` with a `function`, and
  make `run_turn` pass the bytes and the function to the REPL. In `crates/daemon/src/repl.rs`,
  replace `execute(script, budget)` with `call(script: Option<&[u8]>, function: &str, budget)`:
  `Some(bytes)` sends the script between `Ctrl-A` and `Ctrl-D`, reads its reply, and sends
  `<FUNCTION>()` only when that delivery answered with an empty stderr; `None` sends only
  `<FUNCTION>()`. Both exchanges share the one 5 s budget, measured from the first byte written to the
  last delimiter of the last reply, with the existing 1 s bounds on entering and leaving raw mode and
  the 1 s `Ctrl-C` drain; each reply is split at its own delimiters. The renames break two test-only
  implementors that no other task names: `FakeRepl`'s `impl ReplBackend` in
  `crates/daemon/src/control.rs` and `device_run_shapes_are_exact` in `crates/contracts/src/device.rs`,
  which pins the request and the six-member answer - bring both to `call` and to the new request member
  and eight-member answer here. Keep the module and doc comments true to the new contract. The client is
  still the old `plugin_run`, so exclude it from this task's build.
  Verify: `cargo build --workspace --exclude hand`

- [x] 1.2 Cover the new framing where it lives: move the `repl.rs` unit tests to `call`, and add one
  case per new rule - a scriptless call writes exactly `<FUNCTION>()` between `Ctrl-A` and `Ctrl-D`;
  a delivery that raises is reported as the script's failure and no call expression follows; an
  expired delivery answers `Expired` whatever the drained reply holds; the budget is shared rather
  than restarted for the second exchange.
  Verify: `cargo test -p hand-daemon --lib repl`

- [x] 1.3 Deliver once per session. `HeldRepl` gains the digest of the bytes its last successful
  delivery injected, computed without a new dependency; `run_turn` passes `Some(bytes)` when no digest
  is held or the bytes differ and `None` when they agree, and records the digest only when the
  delivery answered with an empty stderr inside the budget. A changed script clears the digest before
  its delivery is attempted, so a failed delivery of new bytes cannot leave older ones behind; a
  dropped handle and a dropped session take the digest with them, and a raised call keeps both.
  `CallOutput` then reports `injected` from that decision instead of the constant 1.1 used.
  `CallFailure::Raised` carries whether the delivery or the call raised, and `run_failure` names the
  script path in one case and the function in the other, with the same cap wording and the same
  `config-invalid` kind; the `control.rs` unit test
  `control_run_reports_a_raised_script_and_keeps_the_handles` constructs that variant literally and
  needs the new field.
  Verify: `cargo build --workspace --exclude hand`

- [x] 1.4 Follow the request and the answer in `crates/daemon/tests/serve_control.rs`: every
  `device.run` case sends a `function` its fixture script defines, asserts the answer's `function` and
  `injected`, and keeps its old assertions about output, truncation, cap and failure kinds. Add the
  bookkeeping cases: two requests for one board with unchanged bytes answer `injected: true` then
  `false`, and the second sees the state the first built; a changed script is delivered again; a
  delivery that raises leaves no digest, so the next request delivers again; a raised call keeps the
  digest; a dropped handle makes the next request deliver. The suite says call, never run.
  Verify: `cargo test -p hand-daemon --test serve_control`

## 2. The command surface

- [x] 2.1 Add the top-level `call` subcommand to `crates/hand/src/cli.rs`: `hand call <FUNCTION>
  --device <HW_ID> [--json]`, the identifier shape enforced by a value parser
  (`[A-Za-z_][A-Za-z0-9_]*` only, no keyword table) and the existing hardware-ID parser on `--device`.
  Delete `PluginCommand::Run` and dispatch `Command::Call` to the client. The help text says the
  command calls one function the board's plugin script defines, that the daemon starts when none
  answers, and that a script already delivered is not delivered again; `hand plugin` lists `check` and
  `info` only. Rename `crates/hand/src/plugin_run.rs` to `crates/hand/src/call.rs`, update `lib.rs`,
  send `function` in `DeviceRunParams`, and rewrite the module comment: the daemon decides which
  script the function comes from and whether it must be delivered, the client sets no deadline, and
  every failure keeps the daemon's kind. Rename `output::plugin_run` to `output::call` and render the
  eight facts in both modes, `injected` always printed as `true` or `false`, the capture after
  `stdout:`; move the renderer's own unit test in `crates/hand/src/output.rs` (today
  `plugin_run_prints_the_six_facts_in_both_modes`, with a six-member literal) to `call` and to eight
  members, since no other task names it.
  Verify: `cargo build -p hand && ./target/debug/hand call --help | head -5`

- [x] 2.2 Move the CLI suites: `crates/hand/tests/plugin_run.rs` becomes `tests/call.rs` with every
  case rewritten to `hand call <FN> --device <HW>`, asserting the eight members and `injected` in both
  modes; add the parser cases (empty, leading digit, a space, a dash and a non-ASCII name rejected by
  the argument parser before any daemon; a keyword such as `for` accepted by the parser and failed by
  the board as `config-invalid`). `cli_shape.rs` asserts `call` exists, `plugin` no longer has `run`,
  and no help text says `plugin run`; `output_modes.rs` asserts the eight facts text mode prints and
  that `injected` is always present, with the stand-in answering the new answer shape.
  Verify: `cargo test -p hand`

## 3. Language

- [x] 3.1 `README.md` and `doc/design.md`: replace the `plugin run` paragraphs with `hand call`,
  stating that the daemon delivers the script once per session, keeps the digest of the delivered
  bytes with the REPL handle, calls the named function, reports `injected`, and still keeps stdout and
  stderr apart; the discovery paragraph names `hand call` as the interface-0 opener. No sentence in the
  docs or the code still says `plugin run`; the main specs are the delta's to change at archive time.
  Verify: `rg -n 'plugin run' README.md doc crates; test $? -eq 1`

## 4. Whole-workspace evidence

- [x] 4.1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` and `cargo doc --workspace --no-deps --document-private-items` all pass.
  Verify: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo doc --workspace --no-deps --document-private-items`

- [x] 4.2 The invariants the change promises: still sixteen error kinds, still the same board
  control-protocol method, still no client deadline. The firmware lives in another repository, so it
  is out of this one's reach and out of this task's evidence.
  Verify: `rg -n 'ALL: \[ErrorKind; 16\]' crates/contracts/src/error.rs && rg -n 'METHOD_DEVICE_RUN: &str = "device.run"' crates/contracts/src/lib.rs`

- [x] 4.3 The canonical package fixture is untouched and still reproduces byte for byte, because the
  board-copy fallback's bytes are what the digest is taken over.
  Verify: `git diff --quiet -- openspec/fixtures/plugin-package && (cd openspec/fixtures/plugin-package && python3 generate.py --check)`

- [x] 4.4 `openspec validate --all --strict` passes with this change in flight.
  Verify: `openspec validate --all --strict`

- [x] 4.5 The one thing only hardware can show: the VM assumption. Record, against the attached
  board `05B8FFD649769855` (`/dev/ttyACM0` = interface 0, `/dev/ttyACM1` = interface 2), a script that
  defines a counter and a function printing it, then `hand call <FN> --device <HW> --json` twice - the
  answers print `1` then `2` with `injected: true` then `false` - then the same call after editing the
  script (new behaviour, counter restarted, `injected: true`), then a mistyped name (fails, and the
  next correct call reports `injected: false`), then a function that raises, then one that loops past
  the 5 s budget (`channel-client-too-slow`), and finally a call that proves the board still answers.
  Raw outputs and the transcript: `/tmp/team/call-board/out/`, `/tmp/team/call-board-acceptance.md`.
  Verify: `test -n "$(ls -A /tmp/team/call-board/out)"`
  OUTPUT: exit 0 - 23 artefacts; `01`/`02` print `1`/`2` with `injected` true/false, `03` re-delivers
  the edited script, `04` fails `config-invalid` on `NameError` and `05` keeps the state
  (`injected: false`), `06` names the raised function, `07` fails `channel-client-too-slow` at 5.02 s,
  `08` still answers, `09` prints the eight text facts, `11` takes the board copy, `13` names the
  script for a failed delivery, `15`/`17` restore the canonical 239-byte package byte-identically, and
  `19`/`20` prove the D4 fix on hardware - a turn that delivered and then expired at 5.01 s leaves the
  digest recorded, so the next call reports `injected: false` instead of re-executing the module.
