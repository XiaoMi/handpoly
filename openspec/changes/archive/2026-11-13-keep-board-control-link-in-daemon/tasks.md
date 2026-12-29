# Tasks

## 1. Contracts

- [x] 1.1 Add the two device methods' shapes to `crates/contracts`: `METHOD_DEVICE_STATUS`,
      `METHOD_DEVICE_PROVISION`, `DeviceStatusParams {dut?}`, `DeviceStatusResult {devices}` with
      the entry shape the CLI prints today, `DeviceProvisionParams {hw_id, path, data}` and
      `DeviceProvisionResult {hw_id, path, size}`, plus a base64 `Bytes` member with the contract
      `ChannelData` already has (`ChannelData` itself unchanged). Re-export from `lib.rs`.
      Verify: `cargo test -p hand-contracts`

- [x] 1.2 Add `crates/daemon/src/control.rs`: a `ControlBackend` trait (`ping`, `put_file`,
      `get_file`), a `ControlBackendFactory` with a production implementation over
      `hand_control_link`, and a manager holding at most one session per `hw_id`. A session opens
      its port on its first turn, keeps it open afterwards - not on turn end, not while idle, no
      timeout - exits when its last sender is dropped, and serves its turns one at a time on one
      blocking thread. A fresh port for the same `hw_id` that differs from the held one replaces
      the session, and every held session whose board the fresh enumeration no longer answers is
      forgotten before that request answers. A held session whose worker has ended is absent as
      far as the next request is concerned: it is replaced rather than served, and a turn its queue
      rejects before any worker took it moves to the fresh session, which is not a replay. Shutdown
      drops every session.
      Verify: `cargo test -p hand-daemon control::`

- [x] 1.3 Serve `device.status` from the daemon: load configured identities, enumerate once, select
      boards as the CLI did (alias or `hw_id`; a configured board that is not enumerated is
      `online` false), ping each through its session, answer `{"devices":[...]}` sorted by `dut`
      then `hw_id`, and fail a selector that names nothing as `channel-not-found` with the hint the
      CLI gives today. `State` holds the `Control` manager, built over a fake
      `ControlBackendFactory` in tests, so the serve loop is driven by a fake board.
      Verify: `cargo test -p hand-daemon --test serve_control status`

- [x] 1.4 Serve `device.provision` from the daemon: one turn per request that resolves the board's
      port, runs `fs.put`, then `fs.get`, then compares the bytes, and answers
      `{hw_id, path, size}` only when they agree. Every board-facing fault is
      `device-provision-failed` with the message text the CLI produces today (missing port, failed
      open, refused put, failed get, mismatch naming size and path). No other request for that
      board can start between the write and the read-back.
      Verify: `cargo test -p hand-daemon --test serve_control provision`

- [x] 1.5 Finish the session rules with tests: queued work for a disconnected client is abandoned
      without touching the board, a started provision runs to completion with its answer discarded,
      an exchange failure drops the session and the next request reopens, an absent board closes
      its session in both methods, a failed abandoned provision leaves no session behind so the
      next request opens a second one, `daemon stop` gives an unfinished request no answer and
      closes every session so the port is free afterwards.
      Verify: `cargo test -p hand-daemon --test serve_control`

## 2. The CLI reaches the board through the daemon

- [x] 2.1 `hand device status` asks the daemon: ensure a daemon answers (the `channel *` path),
      and an `unknown-method` answer becomes `ipc-unavailable` naming the method,
      send one `device.status`, keep the table, the JSON member set, the stderr annotations and the
      exit-code rules exactly as they are, open no port itself, and impose no deadline of its own on
      the request. Update `crates/hand/tests/device_status.rs` to the daemon path.
      Verify: `cargo test -p hand --test device_status`

- [x] 2.2 `hand device provision` asks the daemon: validate the template and plugin first (so a
      broken template is still `config-invalid` with no daemon request), send one
      `device.provision` with the built package and `/product/plugin.pkg`, impose no deadline of
      its own, print `dut` from the template alias with `hw_id`, `path` and `size` from the answer,
      and forward every failure kind and message unchanged. A daemon that answers `unknown-method`
      is `ipc-unavailable` naming the method, with a hint that reaches a daemon of this build.
      Update `crates/hand/tests/device_provision.rs` to the daemon path.
      Verify: `cargo test -p hand --test device_provision`

- [x] 2.3 Remove the CLI's own control-port opening and the tests that drove it directly
      (`status::open_control_port`, the direct path in `provision::provision_with`), keeping the
      renderers and the exit-code rules. No workspace test may still assert a port opened by the
      CLI.
      Verify: `cargo test --workspace`

## 3. Documentation and gates

- [x] 3.1 `doc/design.md` and `README.md`: the daemon holds one control session per board, status
      and provision reach the board through it, one provision is one serialized daemon operation, a
      lost board drops its session, and a departed client's started provision finishes while its
      outcome is confirmed by repeating the command. Remove the claims that status and provision
      open the port themselves or start no daemon.
      Verify: `! grep -n "reads each enumerated board's control link directly" doc/design.md && ! grep -n "taken by opening the port the projection answers for that board" doc/design.md && ! grep -n "opens that port directly" doc/design.md && grep -n "device\.status" doc/design.md && cargo doc --workspace --no-deps --document-private-items`

- [x] 3.2 Whole gate green.
      Verify: `cargo fmt --check && cargo clippy --workspace --all-targets && cargo test --workspace && openspec validate --all --strict`
