# Tasks

## 1. Contracts and the shared reader

- [x] 1.1 Add the daemon method's shapes to `crates/contracts`: `METHOD_DEVICE_READ`,
      `DeviceReadParams {hw_id, path}` and `DeviceReadResult {hw_id, path, data}`, with `data` the
      base64 `Bytes` member `DeviceProvisionParams` already uses, re-exported from `lib.rs`.
      Verify: `cargo test -p hand-contracts`

- [x] 1.2 Add `plugin_package::inspect(&[u8]) -> Result<Layout, PackageError>` beside the builder in
      `crates/daemon/src/plugin_package.rs`, enforcing every format rule the `product-plugin` spec
      states: 4-byte `HPKG` magic, version 1, `header_len` = 16 + `entry_count` × 12, `entry_size`
      12, `total_len` = file length with the last section ending there, reserved type 0 refused,
      exactly one manifest and one script, unknown types above 2 kept in the returned `Layout`,
      offsets 4-byte aligned, strictly ascending by type, non-overlapping, at or after `header_len`,
      every gap byte 0, no length overflow. `PackageError` carries one sentence naming the first
      rule that broke. Retire the test-only decoder in favour of `inspect` so one implementation
      decides, keeping its byte-level cases and adding the canonical vector. `build_with_layout`
      and its `Layout` stay unchanged.
      Verify: `cargo test -p hand-daemon plugin_package::`

- [x] 1.3 Prove the reader and the checked-in vector agree end to end: `package_fixture.rs` runs
      `inspect` on `openspec/fixtures/plugin-package/plugin.pkg` and asserts the `Layout` the builder
      produces from the fixture tree is equal to it, so a package the host publishes is one the
      reader accepts with the same offsets.
      Verify: `cargo test -p hand-daemon --test package_fixture` and `python3 openspec/fixtures/plugin-package/generate.py --check`

## 2. The daemon method

- [x] 2.1 Add `Turn::Read {path, reply}` and `Control::read(hw_id, port, path)` to
      `crates/daemon/src/control.rs`: one turn on the board's session that opens the port on the
      session's first turn, calls `ControlBackend::get_file` for the whole file, and answers the
      bytes. `get_file` reports `ReadError {kind: Option<&'static str>, detail: String}` - the
      board's own error word when it answered with one, `None` for a transport failure - so the
      caller can tell "not published" from "stopped answering"; `device.provision`'s read-back keeps
      reporting every `ReadError` as a provisioning failure. Every existing session rule applies unchanged: the turn waits for those queued ahead of
      it, a discarded caller's turn is abandoned before it opens anything, a failed exchange forgets
      the session, a fresh port replaces a stale one, and shutdown drops the sessions. Cover the new
      turn with the fake board the module's tests already use.
      Verify: `cargo test -p hand-daemon control::`

- [x] 2.2 Serve `device.read` from `crates/daemon/src/server.rs`: decode `{hw_id, path}`, resolve the
      board's control port from one bench snapshot, run `Control::read`, and answer
      `{hw_id, path, data}`. A selector with no enumerated board is `channel-not-found` with a hint
      naming only the 16-digit `hw_id` spelling, since this command's parser refuses an alias. A
      failure with no board answer - the port cannot be opened, the port
      disappears, the exchange times out or the answer is malformed - is `channel-offline` naming the
      board and the reason. A `ReadError` whose board kind is `path-unknown` is `config-invalid`
      naming the path, stating that nothing is stored there, and hinting that `hand device provision`
      publishes it; a board error of any other kind is
      `channel-offline` carrying that board kind's text. A path the link would refuse is
      `invalid-request`, decided before any port is opened. No new error kind is introduced.
      Verify: `cargo test -p hand-daemon --test serve_control read`

- [x] 2.3 Extend `crates/hand/tests/common/mod.rs` so the stand-in daemon can answer `device.read`:
      add `ControlStandIn::start_with_read(sandbox, status, provision, read)`, keep `start` answering
      `unknown-method` for it so existing tests stay untouched, and record the read request like the
      others.
      Verify: `cargo test -p hand --test device_status --test device_provision`

## 3. The command

- [x] 3.1 Add `hand plugin info --device <HW_ID> [--json]` in `crates/hand/src/plugin_info.rs` and
      wire it in `cli.rs`: validate the hardware ID with the parser `device provision` uses before
      any endpoint is resolved, ensure a daemon answers, call `device.read` for
      `/product/plugin.pkg` on the deadline-free path, decode the bytes, run
      `plugin_package::inspect`, and report `{hw_id, path, package}` through
      `output::plugin_info`, which reuses the check's `section_object`/`section_line` helpers.
      Failures print nothing on stdout and keep the kind the daemon reported; a `--device` that names
      no board is `channel-not-found`, a control port that cannot be opened or an exchange that fails
      without a board answer is `channel-offline`, a board answer of `path-unknown` or a file that
      breaks a format rule is `config-invalid` naming the path and the reason, and an older daemon is
      `ipc-unavailable` naming the method.
      Verify: `cargo test -p hand --test plugin_info`

- [x] 3.2 Cover the command's own cases in `crates/hand/tests/plugin_info.rs` with the stand-in
      daemon: the canonical package reports 239 bytes with a manifest at 40 and the script after it;
      an unknown type 3 is reported without a name; a truncated file, a missing script entry and a
      non-zero padding byte each fail as `config-invalid` with empty stdout and non-zero exit; a
      board with no file fails as `config-invalid`; an exchange failure is `channel-offline`; an
      unknown board is `channel-not-found`; `--json` prints exactly one object whose `package` equals
      the object `hand plugin check --json` prints for the fixture document; text mode prints the
      same facts; a bad `--device` spelling fails before any daemon is started.
      Verify: `cargo test -p hand --test plugin_info`

## 4. Documentation and the whole workspace

- [x] 4.1 Correct the two stale `cli.rs` doc comments that still say `device provision` and
      `device status` read the control link directly and start no daemon, and document the new
      command: one line in `README.md`'s command list and one paragraph in `doc/design.md` beside
      the check's, stating that the read goes over the held session, that validation is structural
      and host-side, and that the script is never executed.
      Verify: `cargo doc --workspace --no-deps --document-private-items` and `rg -n "plugin info" README.md doc/design.md`

- [x] 4.2 Whole-workspace gate on the finished snapshot: formatting, lints, every test, and the
      strict spec validation.
      Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && openspec validate --all --strict`
