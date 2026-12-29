## 1. Selection lives in the daemon

- [x] 1.1 `crates/contracts/src/device.rs`: `DeviceRunParams` becomes `{device?: String, function:
  String}` - `device` carries a configured alias or a `hw_id` and is absent when the caller named no
  board, so it is `Option<String>` with `#[serde(default, skip_serializing_if = "Option::is_none")]`,
  and the struct carries `#[serde(deny_unknown_fields)]` so a pre-change client's `hw_id` is refused
  instead of being read as "no selector". Update the struct's rustdoc to say which spellings the
  daemon resolves and that the answer's `hw_id` is the resolved board. Cases: an absent member decodes
  to `None` and a present one to the string it spells; a request carrying `hw_id` is a decode error;
  `None` serializes without the member.
  Verify: `cargo test -p hand-contracts`

  OUTPUT: exit 0 - 42 passed, 0 failed; `device_run_params_hold_an_optional_selector` proves a present
  member decodes, an absent one is `None`, `None` serializes to `{"function":"step"}`, and
  `{"hw_id":…,"function":…}` is a decode error.

- [x] 1.2 `crates/daemon/src/control.rs`: add the selection beside [`Bench`] - `Bench::select(&self,
  selector: Option<&str>) -> Result<Selected, DiscoveryError>` with
  `Selected { hw_id, dut, port }` - so the rule is pure over the bench snapshot and testable without a board. A selector matches a configured
  `alias` first and an enumerated `hw_id` second (`channel-not-found` naming the selector otherwise,
  hint naming both spellings and `hand device list`); an alias that resolves to a board with no control
  port is `channel-not-found` naming the alias and the board; no selector takes the only `ports` entry,
  answers `channel-not-found` with "no board enumerates a control port" on an empty map, and answers
  `channel-attribution-ambiguous` naming every candidate's `dut` when several do. `dut` is the alias a
  file claims the board with, else the `hw_id`. Cases: alias selects; `hw_id` selects; an alias that
  spells another board's `hw_id` wins; absent selector with one, zero and several candidates; an alias
  to an absent board; a selector that matches nothing.
  Verify: `cargo test -p hand-daemon --lib control`

  OUTPUT: exit 0 - 53 passed, 0 failed; the eight `control_select_*` cases cover alias, `hw_id`,
  alias-beats-`hw_id`, the only board (with an absent configured DUT not deciding), the empty bench,
  several boards naming each `dut`, an alias to an absent board, and a selector that matches nothing.

- [x] 1.3 `crates/daemon/src/server.rs`: `device_run` takes `selector: Option<&str>`, calls
  `bench.select(selector)?` before anything else; the selection carries the control port it looked
  up, and `device_run` uses the resolved `hw_id` for the REPL lookup, the local-script read and
  `Control::call`; the `METHOD_DEVICE_RUN` arm passes `params.device.as_deref()`.
  Replace `CALL_HW_ID_HINT` with the selector's hint. The resolution stays outside the turn, so no
  budget or queueing changes, and it must not call `warm_bench` or `Control::warm`. Cases in
  `crates/daemon/tests/serve_control.rs` over the fake bench: a call by alias runs on that board and
  answers its `hw_id`; a call without `device` on a one-board bench answers; two enumerated boards
  answer `channel-attribution-ambiguous` naming both `dut`s with a hint naming `--device`, and no turn
  is served; a zero-board bench answers `channel-not-found`; a request carrying `hw_id` instead of
  `device` is refused as an invalid request and serves no turn; and with warming enabled but its sweep
  never ticking, a call that names no board answers `injected: true`, proving the resolution itself
  warms nothing.
  Verify: `cargo test -p hand-daemon --test serve_control`

  OUTPUT: exit 0 - 74 passed, 0 failed, including `device_call_selects_a_board_by_alias`,
  `device_call_takes_the_only_board_without_a_selector`,
  `device_call_refuses_two_boards_without_a_selector`,
  `device_call_refuses_an_empty_bench_without_a_selector`,
  `device_call_refuses_a_request_carrying_hw_id` (invalid request, zero opens) and
  `device_call_resolution_warms_nothing` (warming on, 3 600 s interval, `injected: true`). The
  two-board case also asserts the second candidate's control and REPL ports were never opened, so
  "neither board is called" is what it proves.

- [x] 1.4 `crates/hand/src/cli.rs`, `crates/hand/src/call.rs` and the two CLI suites: `Call.device`
  becomes `Option<String>` with `value_parser = board_selector_arg`, which refuses an empty selector
  (exit 2) and forwards every other spelling; its `value_name` becomes `DEVICE` and the subcommand's
  about text says "configured alias or 16-digit hw_id" and that omitting it calls the bench's only
  board. `call::run` takes `Option<&str>` and sends `{device?, function}`. In
  `crates/hand/tests/call.rs`, the request assertions become `device`, and the parser cases become: an
  empty `--device` fails before any daemon, and a lowercase-hex spelling now reaches the daemon and
  forwards its `channel-not-found`; `crates/hand/tests/cli_shape.rs`'s `hand call --help` expectation
  becomes `--device <DEVICE>`, while its `device setup`/`plugin info` neighbours stay as they are.
  Verify: `cargo test -p hand --test call && cargo test -p hand --test cli_shape`

  OUTPUT: exit 0 - `call` 15 passed, `cli_shape` 9 passed; the request body carries `device` (and no
  member at all when the selector is omitted), an empty `--device` exits 2 before any endpoint, a
  lowercase 16-hex spelling reaches the daemon and forwards its `channel-not-found` at exit 1, and
  `hand call --help` prints `--device <DEVICE>` while `device setup`/`plugin info` still print
  `--device <HW_ID>`; `the_call_failures_keep_their_kinds` now has seven rows, including the
  `channel-attribution-ambiguous` the command's own rustdoc advertises.

## 2. Documentation

- [x] 2.1 `README.md` and `doc/design.md`: the call entry and its design paragraph state the invocation
  `hand call <FUNCTION> [--device <DEVICE>] [--json]`, that `DEVICE` is a configured alias or a 16-digit
  `hw_id`, that omitting it calls the bench's only control port, the two reused kinds, and that
  resolution is a bench read which neither warms nor consumes a budget. The design paragraph keeps the
  trigger-set sentence next to it. `hand device setup` and `hand plugin info` text stays as it is.
  Verify: `rg -n 'hand call <FUNCTION> \[--device <DEVICE>\]' README.md doc/design.md && rg -n 'only board|only control port' README.md doc/design.md | head`

  OUTPUT: exit 0 - `README.md:14` and `doc/design.md:116` both state the invocation, the two `DEVICE`
  spellings, the default, the two reused kinds and that resolution warms nothing and consumes no
  budget; `doc/design.md:120` gains the new failure cases; the warming trigger-set bullet is unchanged.

## 3. Surfaces that must not move

- [x] 3.1 No new error kind, no new board protocol method, no firmware: `ErrorKind::ALL` still holds
  sixteen entries, the contracts still declare seven IPC methods with the five `device.*` among them,
  and `--help` for `device setup` and `plugin info` still says 16 uppercase hexadecimal digits.
  Verify: `cargo test -p hand-contracts && test $(rg -c 'pub const ALL: \[ErrorKind; 16\]' crates/contracts/src/error.rs) -eq 1 && test $(rg -c 'pub const METHOD_' crates/contracts/src/lib.rs) -eq 7 && test $(rg -c 'pub const METHOD_DEVICE_' crates/contracts/src/lib.rs) -eq 5 && test $(rg -c '16 uppercase hexadecimal' crates/hand/src/cli.rs) -eq 2`

  OUTPUT: exit 0 - 42 passed; the four counts are 1, 7, 5 and 2; `device setup --help` and
  `plugin info --help` still print "exactly 16 uppercase hex digits".

- [x] 3.2 The change validates strictly.
  Verify: `openspec validate select-call-board-by-alias-or-default --strict`

  OUTPUT: exit 0 - `Change 'select-call-board-by-alias-or-default' is valid`.

## 4. Evidence

- [x] 4.1 The whole workspace is green, clippy and rustdoc clean, with the serial-port tree masked so
  the host's attached board does not decide a test's result.
  Verify: `cargo fmt --check && bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo doc --workspace --no-deps --document-private-items'`

  OUTPUT: exit 0 - `cargo fmt --check` silent, and every suite green (`serve_control` 74,
  `device_setup` 18 with the serial tree masked, `cli_shape` 9, `call` 15, the daemon lib 311,
  contracts 42), clippy and rustdoc with no warning; outside the mask the pre-existing
  `device_setup::no_port_reports_the_board_and_the_published_path` fails because this host's board
  enumerates.

- [x] 4.2 Real-board acceptance on `05B8FFD649769855` (VID `2e8a`, PID `0009`, `/dev/ttyACM0` =
  interface 0, `/dev/ttyACM1` = interface 2) in an isolated `XDG_CONFIG_HOME` whose
  `hand/devices/<HW_ID>.json` declares an alias: (i) `hand call step --device <HW_ID> --json` reports
  `hw_id` = that board; (ii) `hand call step --device <alias> --json` reports the same `hw_id` and runs;
  (iii) with no `--device`, a bench holding only this board answers and reports the same `hw_id`;
  (iv) a typo'd alias fails as `channel-not-found` naming the spelling with the hint, exit 1, empty
  stdout. Record every command's stdout and stderr as `<step>.out`/`<step>.err` plus one
  `$ command` / `exit N` pair per run in a `transcript.log`, with `git status --short` and
  `git log --oneline -1` beside them, under `/tmp/team/select-board/out/`. Multi-board and no-board
  stay with 1.3, because this host has one board and unplugging needs root. The lead runs this before
  Gate 3; the coder does not need a board.
  Verify: `test -s /tmp/team/select-board/out/01-call-by-hw-id.out && test -s /tmp/team/select-board/out/02-call-by-alias.out && test -s /tmp/team/select-board/out/03-call-without-device.out && test -s /tmp/team/select-board/out/04-unknown-alias.err && test -s /tmp/team/select-board/out/07-git-status.out && test $(grep -c '^exit ' /tmp/team/select-board/transcript.log) -eq 12 && test $(grep -c '^\$ ' /tmp/team/select-board/transcript.log) -eq 12`
  OUTPUT: exit 0 - on the reviewed tree (`out/07-git-status.out` = the ten changed files plus the
  untracked change directory, `out/08-git-log.out` = `966a52f`), run 2026-11-15 16:41 with the daemon
  started and its sweep given 3 s first: `01-call-by-hw-id.out` prints `('select', 1)`, `02-call-by-alias.out`
  `('select', 2)` and `03-call-without-device.out` `('select', 3)`, all with
  `hw_id: 05B8FFD649769855`, `source: local` and `injected: false`, so one board answered three
  spellings on one session; `04-unknown-alias.err` is `channel-not-found` naming `bench-lokk` with the
  `--device` hint, exit 1 and an empty stdout; `05-call-help.out` prints `--device <DEVICE>`,
  `06-device-list.out` reports `dut: bench-lock` for that board, and `09`/`10` show the daemon stopped.
  Transcript: `/tmp/team/select-board-acceptance.md`.
