# Tasks

## 1. The host half of the control link

- [x] 1.1 Wire the crate. Add `crates/control-link` to the workspace members, add
  `minicbor = "2"` and `hand-control-link = { path = "crates/control-link" }` to
  `[workspace.dependencies]`, create `crates/control-link/Cargo.toml` (package
  `hand-control-link`, workspace edition and lints, dependencies `minicbor` and `serialport`), and
  add `hand-control-link = { workspace = true }` to `crates/hand/Cargo.toml`. Create `src/lib.rs`
  with the module list and crate docs that name `openspec/specs/control-link/spec.md` and
  `openspec/fixtures/control-link/` as the authoritative definition and bytes, and that say the
  protocol text is never copied into this crate. Leave the modules out until their task lands.
  Verify: `cargo build -p hand-control-link && grep -q 'openspec/specs/control-link/spec.md' crates/control-link/src/lib.rs && grep -q 'openspec/fixtures/control-link/' crates/control-link/src/lib.rs && grep -q 'minicbor' Cargo.toml && grep -q 'hand-control-link' crates/hand/Cargo.toml` exits 0.

- [x] 1.2 Framing: `src/cobs.rs` and `src/frame.rs`. COBS encodes a payload so no `0x00` survives,
  and decodes it, writing no trailing `0x00` for the last block and expecting none. A frame is a
  `0x00` delimiter, the encoded payload, and a closing `0x00`; both delimiters count toward the
  4096-byte limit; consecutive delimiters are an empty frame that is skipped without being
  delivered; a COBS fault, a missing closing delimiter at end of stream, and an oversized frame are
  a `malformed-frame`-class error that does not poison the next frame. Unit tests cover: a payload
  with an interior `0x00` round-tripping, the pinned `pong.res.bin` payload byte count, an empty
  frame skipped, two frames in one read delivered in order, a frame split mid-block across reads,
  an oversized frame refused at the limit and accepted at the limit, a bad code byte refused, and a
  good frame after a refused one delivered.
  Verify: `cargo test -p hand-control-link --lib cobs:: 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed' && cargo test -p hand-control-link --lib frame:: 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed'` exits 0.

- [x] 1.3 Payload codec: `src/cbor.rs`. Encode and decode exactly one CBOR item from the permitted
  set — integers, byte strings, text strings, arrays, maps, `false`, `true`, `null` — with
  definite lengths only, shortest-form integers, and no repeated key. Decoding rejects an
  indefinite-length string, array or map, a break, a tag, a float, a repeated key, a truncated
  item, bytes after the first item, and a non-map top level, all as the same `malformed-frame`
  class. Tests cover each rejection, the pinned `error.res.bin` payload decoding, and the pinned
  pong result encoding byte for byte.
  Verify: `cargo test -p hand-control-link --lib cbor:: 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed'` exits 0.

- [x] 1.4 Message shapes: `src/message.rs`. A request is `{"id","method","params"?}` in that key
  order with `method` `ping`; a response is `{"id","result"}` or `{"id","error":{"kind","message"}}`
  in that key order. A ping result carries `protocol`, `firmware`, `hw_id`, `uptime` (u64) and
  `mp_runtime` (a map carrying `heartbeat` as u32) in exactly that order. Unknown keys at every
  level are ignored; a missing or wrongly typed required member is an `invalid-params` failure, not
  a malformed frame. The three wire kinds decode into three distinct error values carrying the
  board's message unchanged. Tests cover: a request with no `params` omitting it, unknown keys
  ignored in the request, the result and `mp_runtime`, a result missing `uptime` refused as
  `invalid-params`, and each of the three kinds decoding distinctly.
  Verify: `cargo test -p hand-control-link --lib message:: 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed'` exits 0.

- [x] 1.5 Session: `src/link.rs`. `Link<S: Read + Write>` sends one request at a time, allocating
  `id`s from `1` upward and never reusing one on a link, and completes the request whose `id` the
  answer repeats. It gives each request a budget that defaults to one
  second and is configurable per link, reports a missing answer as a timeout while leaving the link
  usable, discards and counts a frame that cannot be an answer (no `id`, `id` `0`, event-shaped,
  or an `id` nothing waits for) without failing the outstanding request, and exposes those two
  counters. Tests drive it over an in-memory `Read + Write`: two requests get ids 1 and 2; a late
  answer to request 1 arriving during request 2 is ignored and counted while request 2 completes; an
  event-shaped frame arriving before the answer is ignored and counted and the answer still
  completes the request; an answer with `id` `0` and one with an unrelated id are ignored; a silent
  peer times out and the next request on the same link succeeds; an error answer leaves the link
  usable for the next request.
  Verify: `cargo test -p hand-control-link --lib link:: 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed'` exits 0.

- [x] 1.6 Port seam: `src/serial.rs`. One function opens an operating-system port and returns
  something implementing `Read + Write`, at 115200 baud, 8 data bits, no parity, one stop bit, no
  flow control, with a read timeout equal to the link's exchange budget. Nothing here enumerates or
  discovers ports, and no other module in the crate names `serialport`. Tests cover: a missing port
  path returning an error that carries the path, and the settings and timeout constants being the
  ones the design names.
  Verify: `cargo test -p hand-control-link --lib serial:: 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed' && test "$(grep -rl 'serialport::' crates/control-link/src)" = "crates/control-link/src/serial.rs"` exits 0.

- [x] 1.7 Canonical vectors and memory-channel tests: `crates/control-link/tests/vectors.rs`. Read
  `../../openspec/fixtures/control-link/` relative to `CARGO_MANIFEST_DIR`; never copy a vector into
  the crate. Byte equality: the `ping` request at `id` `1` with no arguments encodes to
  `ping.req.bin`; the pinned values `protocol` `0`, `firmware` `0.1.0+fixture`, `hw_id`
  `DD8FF4B190955835`, `uptime` 4296201863 and `mp_runtime.heartbeat` 4242 encode to `pong.res.bin`
  (113 bytes); `error.res.bin` decodes to the `invalid-params` failure with the message
  `params: expected a map`; `invalid-indefinite.bin` fails as the malformed-frame class. Then over
  an in-memory link: one read carrying two frames delivers both in order, a half frame completed by
  a second read delivers one message, an oversized frame is refused and the following frame is
  delivered, a bad COBS frame is refused and the following frame is delivered, an empty frame
  produces no message, a silent peer times out and the next exchange succeeds, a late answer is
  discarded and counted, and an error answer is followed by a normal exchange.
  Verify: `cargo test -p hand-control-link --test vectors 2>&1 | grep -Eq 'test result: ok\. (1[0-9]|[2-9][0-9]) passed'` exits 0.

## 2. Discovery

- [x] 2.1 `crates/daemon/src/discovery.rs` gains `project_port_map(&[SerialPortInfo]) -> Result<BTreeMap<String, String>, DiscoveryError>`, the `hw_id → control port name` projection beside `project_ports`: same filters, same malformed-or-missing-serial failure, no port opened and no platform-specific path lookup. Repeated reports of one `hw_id` collapse to the port name that sorts first. Add the production
  wrapper the command calls over the real enumeration, and export both from
  `crates/daemon/src/lib.rs`. Tests cover: a control interface projecting to its port name, the REPL interface, the CH344 and an unrelated port ignored, a missing and a malformed serial failing as `device-discovery-failed`, repeated reports collapsing to the smallest name, and `project_ports` still answering the sorted `hw_id` list for the same input.
  Verify: `cargo test -p hand-daemon --lib project_port_map 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed' && grep -q 'project_port_map' crates/daemon/src/lib.rs` exits 0.

## 3. The command

- [x] 3.1 `crates/hand/src/status.rs`: the whole `device status` pipeline over two injected
  closures — one returning the port map, one opening a port — so no unit test reaches USB. It
  resolves the identity configuration for aliases, builds one entry per enumerated board (an alias
  when a configuration claims the board, else the `hw_id`), reports a configured DUT named by
  `--dut` even when its board is not enumerated, exchanges one `ping` per entry, and maps the
  outcome to `reachable` with the live members or to an `error` string. `--dut` resolves by alias or
  `hw_id` and fails as `channel-not-found` with a hint when nothing matches. A discovery failure is
  propagated with no partial result. Tests cover: two boards both reachable; one reachable and one
  whose open fails; `--dut` selecting by alias; `--dut` selecting a configured board with no
  enumerated port, reported with `no control port enumerated`; `--dut` matching nothing failing as
  `channel-not-found`; a silent port reported with `no response within 1000 ms`; an error answer
  producing `reachable` false with `<kind>: <message>`; and no board enumerated yielding an empty
  report and a non-zero status.
  Verify: `cargo test -p hand --bin hand status:: 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed'` exits 0.

- [x] 3.2 CLI wiring: `DeviceCommand::Status { dut, json }` with `--dut` optional and `--json`,
  dispatched to the new command, `mod status;` in `crates/hand/src/main.rs`, and the help text
  mentioning that it reads the board control link without a daemon. No IPC method and no daemon
  start on this path.
  Verify: `cargo run -q -p hand -- device status --help 2>&1 | grep -q -- '--dut' && cargo run -q -p hand -- device status --help 2>&1 | grep -q -- '--json' && cargo run -q -p hand -- device --help 2>&1 | grep -q 'status'` exits 0.

- [x] 3.3 Output: `crates/hand/src/output.rs` renders the report. `--json` prints one object whose
  `devices` array is sorted by `dut` then `hw_id`, each entry carrying exactly the members the spec
  names and omitting the live members of an unreachable board. The default mode prints one table
  headed `DUT`, `HW_ID`, `FIRMWARE`, `UPTIME`, `HEARTBEAT`, with `unreachable` in `FIRMWARE` and `-`
  in `UPTIME` and `HEARTBEAT` for an unreachable board, and one stderr line per unreachable board
  naming the board and the reason. stdout carries nothing but the report. Put these tests in a
  `mod tests` in `output.rs` and name each one after the case it pins, so they are selectable as
  `output::tests::status…`.
  Verify: `cargo test -p hand --bin hand output::tests::status 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed'` exits 0.

- [x] 3.4 `crates/hand/tests/device_status.rs`: drive the real binary where the host cannot
  interfere, using the existing sandbox harness. Cases: `--dut` naming an alias no configuration
  declares fails with exit `1`, stdout empty and a structured `channel-not-found` error on stderr;
  `--dut` naming a configured DUT whose `hw_id` is not enumerated exits `1`, prints one entry with
  `online` false and `reachable` false plus `no control port enumerated`, in both modes, and stderr
  holds a reason line that is not a JSON error object; a malformed `--dut`-less invocation with an
  unknown flag exits `2`; and the command starts no daemon, asserted through the sandbox's status
  probe after the run.
  Verify: `cargo test -p hand --test device_status 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed'` exits 0.

- [x] 3.5 `crates/hand/tests/cli_shape.rs`: the test that pins the `device` subcommand surface
  currently expects exactly `list` and `setup`. Extend it to expect `status` beside them, and assert
  the new subcommand's `--dut` and `--json` help the way the neighbouring cases assert theirs. Change
  nothing else in that file.
  Verify: `cargo test -p hand --test cli_shape device 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed' && grep -q '"status"' crates/hand/tests/cli_shape.rs` exits 0.

- [x] 3.6 `crates/hand/tests/cli_shape.rs`: the test is still named
  `device_commands_are_list_and_setup` although it now asserts three subcommands. Rename it and its
  comment so the name says what it pins. Change nothing else.
  Verify: `cargo test -p hand --test cli_shape device 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed' && ! grep -q 'device_commands_are_list_and_setup' crates/hand/tests/cli_shape.rs` exits 0.

- [x] 3.7 `crates/control-link/src/message.rs` and `crates/control-link/src/cbor.rs`: the module docs
  restate the envelope and the permitted subset. D4 asks them to name the authoritative definition
  instead of restating it, so cut each restatement to a pointer at
  `openspec/specs/control-link/spec.md` and keep only what a reader of the module needs to find its
  way. Behaviour and tests are untouched.
  Verify: `cargo test -p hand-control-link 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed' && grep -q 'openspec/specs/control-link/spec.md' crates/control-link/src/message.rs && grep -q 'openspec/specs/control-link/spec.md' crates/control-link/src/cbor.rs && ! grep -q 'no indefinite-length' crates/control-link/src/cbor.rs` exits 0.

- [x] 3.8 Sorting is applied twice: once where the report is built and once where it is rendered. One
  owner only: the report carries the canonical order — sorted by `dut`, then `hw_id` — and the
  renderer prints what it is given. Remove the other sort, keep every test green, and keep the JSON
  and the table in that order.
  Verify: `cargo test -p hand --bin hand 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed' && cargo test -p hand --test device_status 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed'` exits 0.

- [x] 3.9 `crates/hand/src/output.rs`: the renderer currently fills the live members with
  `unwrap_or_default()`, so a half-populated entry would print a zero reading. Render the live
  members only from a state that carries them together with `reachable`, so the impossible entry
  cannot be expressed. Every reachable and unreachable entry keeps its bytes.
  Verify: `cargo test -p hand --bin hand output::tests::status 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed' && ! grep -q 'unwrap_or_default()' crates/hand/src/output.rs` exits 0.

- [x] 3.10 `crates/hand/src/output.rs`: after task 3.8 the renderer prints the report's order, but its
  doc still promises to sort. Say what the function does — print the report in the canonical order it
  carries — and point at `StatusReport` for the invariant instead of restating it. Change no
  behaviour.
  Verify: `cargo test -p hand --bin hand output::tests::status 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed' && ! grep -q 'array is sorted by' crates/hand/src/output.rs` exits 0.

- [x] 3.11 The ordering rule has no test that can fail: every existing case has `dut` order equal to
  `hw_id` order, and the renderer test's fixture is already sorted. In `crates/hand/src/status.rs`,
  add a unit test with two configured aliases whose `dut` order is the reverse of their `hw_id`
  order — `zeta-lock` on `1111111111111111` and `alpha-lock` on `2222222222222222` — and assert the
  report lists `alpha-lock` first, so removing the sort fails the test. In `crates/hand/src/output.rs`,
  name and comment the status JSON test so it pins pass-through rather than a sort the renderer no
  longer performs.
  Verify: `cargo test -p hand --bin hand status::tests::status_orders 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed' && cargo test -p hand --bin hand 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed'` exits 0.

## 4. Documentation

- [x] 4.1 `doc/design.md`: §1.1 records that one command reads the control link directly from the
  CLI and why the daemon is not involved; §1.3 gains `minicbor` for the wire payload; §1.4 lists
  `crates/control-link` and stops claiming the control-link client lives in `crates/daemon`; §3
  records `device status` with its shapes, exit codes, the port projection, and both rulings — an
  event-shaped or unaddressed frame is ignored and counted, and a late answer is discarded and
  counted.
  Verify: `grep -q 'crates/control-link' doc/design.md && grep -q 'minicbor' doc/design.md && grep -q 'device status' doc/design.md && grep -qi 'late answer' doc/design.md && grep -qi 'event-shaped' doc/design.md && ! grep -q 'board control-link client\.$' doc/design.md` exits 0.

- [x] 4.2 `README.md` lists the new command in "Current capabilities": one bullet naming
  `hand device status [--dut <DUT>] [--json]` and saying it reads each online board's live state
  once over the control link, with no polling.
  Verify: `grep -q 'hand device status' README.md` exits 0.

## 5. Gates

- [ ] 5.1 Every quality gate passes: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo doc --workspace --no-deps --document-private-items`, `cargo test --workspace`.
  Verify: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && test -z "$(cargo doc --workspace --no-deps --document-private-items 2>&1 | grep -E '^(warning|error)')" && cargo test --workspace > /tmp/gate-tests.log 2>&1; test $? -eq 0 && grep -q 'test result: ok' /tmp/gate-tests.log && ! grep -q 'test result: FAILED' /tmp/gate-tests.log` exits 0.
  **Left unticked on a recorded environment exception, not on a failure of this change.** `cargo fmt
  --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo doc --workspace
  --no-deps --document-private-items` are clean, and `env TMPDIR=/tmp cargo test --workspace
  --no-fail-fast` reports 483 passed and exactly one failure:
  `crates/hand/tests/channel_commands.rs::channel_ls_reports_a_plugin_degradation_after_install`.
  That test is red because this workstation currently has an unconfigured HAND board attached
  (`DD8FF4B190955835`): `channel ls` answers an implicit row for it, and the test's first-row
  assertion expects the configured alias `lock-1`. It fails identically on clean HEAD `2a69c77`
  with this change stashed, so it is not a regression here: every other test target is green. The
  test's environment dependence is to be fixed by a later, separate change; this change does not
  touch it. The workspace suite must be run as `env TMPDIR=/tmp cargo test --workspace` on this
  workstation, because a longer temporary directory pushes the daemon socket path past the 108-byte
  `sun_path` limit and produces a batch of spurious `ipc-unavailable` failures.
