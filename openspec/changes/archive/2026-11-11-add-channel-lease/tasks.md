# Tasks

## 1. Shared lease contracts

- [x] 1.1 Add `ChannelState::Lent`, `ErrorKind::ChannelLent`, the `channel.lend`/`channel.release` method constants, and the exact lend/release request and result types in `crates/contracts/src/channel.rs` and `crates/contracts/src/error.rs`; pin literal wire names, exact fields, canonical result ordering support, `-32000` domain classification, and unchanged protocol version `1`, with no unknown-state fallback.
  Verify: `cargo test -p hand-contracts`.

## 2. Worker and manager lease state

- [x] 2.1 Implement `WorkerCommand::Close { reply }` in `crates/daemon/src/channel/worker.rs` and update the fake serial boundary in `crates/daemon/src/channel/serial.rs`; prove the backend is dropped before ack, earlier open/write commands finish before close, later generation-mismatched writes cannot touch the port, offline close acknowledges, and the worker remains reusable without being joined.
  Verify: `cargo test -p hand-daemon channel::worker::tests`.

- [x] 2.2 Implement atomic group acquisition and the active lease registry in `crates/daemon/src/channel/manager.rs`: one-snapshot DUT/alias resolution, nonempty unique groups, bound-offline lending, whole-group reservation, concurrent close waits without holding the state or a global operation lock, attachment termination, one commit point, opaque tokens, exact results, and `channel-lent` for every overlapping lend including the same owner's identical retry; cover validation failures, close-ack gating with other-client progress, uncertain close safety, unrelated capture, frozen reads, and reserved/lent send/attach/input rejection with focused manager tests.
  Verify: `cargo test -p hand-daemon channel::manager::tests`.

- [x] 2.3 Implement explicit and automatic lease release in `crates/daemon/src/channel/manager.rs`: owner/token validation, per-owner idempotent completed-token results, stale-token ABA protection, immediate reconciliation without waiting for `Opened`, occupied-port offline retry, same-board ring retention, owner cleanup, pending-acquisition disconnect handling, shutdown open suppression, and lease lifecycle diagnostics; include wrong-owner, unknown-token, repeated-release, disconnect, and logging tests.
  Verify: `cargo test -p hand-daemon channel::manager::tests`.

- [x] 2.4 Update reconciliation and lifecycle handling in `crates/daemon/src/channel/manager.rs` so hotplug, ambiguity, and valid configuration changes never offline/reopen/resize a reserved or lent slot, release bypasses global failures, and a different `hw_id` cannot retire/remap or inherit a reserved, unresolved-close, or active lease; test mid-acquisition port remap and replacement, original-board return, deferred settings, conflict-time release, replacement after failure/release with fresh rings, and frozen old-ring reads before replacement.
  Verify: `cargo test -p hand-daemon channel::manager::tests`.

## 3. IPC ownership and persistent client session

- [x] 3.1 Extend `crates/daemon/src/server.rs` and focused tests in `crates/daemon/tests/serve_lease.rs` with per-connection owner ids and exact `channel.lend`/`channel.release` dispatch, and add the lease-specific top-level error summary in `crates/daemon/src/discovery.rs`; cover successful results, missing-id notifications, malformed groups/tokens, unknown channels, same-owner and cross-owner conflicts, global errors, wrong-owner release, correct `channel-lent` summaries, and no partial side effects, while proving the public CLI shape gains no lend/release command.
  Verify: `cargo test -p hand-daemon --test serve_lease && cargo test -p hand --test cli_shape`.

- [x] 3.2 Add normal owner cleanup and the abort-safe connection guard in `crates/daemon/src/server.rs` with synchronous `ConnectionClosed(owner)` enqueueing and asynchronous manager release, allowing only the minimal existing-queue API exposure in `crates/daemon/src/channel/manager.rs` if the server guard requires it; mark shutdown before connection drain and drain queued owner closures deterministically so cleanup cannot reopen, and prove normal EOF, process-style socket drop, aborted connection tasks, shutdown with an idle lease, and unrelated-connection survival through real-socket tests in `crates/daemon/tests/serve_lease.rs`.
  Verify: `cargo test -p hand-daemon channel::manager::tests && cargo test -p hand-daemon --test serve_lease`.

- [x] 3.3 Add the typed long-lived `LeaseSession` and focused unit tests to `crates/hand/src/client.rs` in the existing binary target, and export the new lease contracts from `crates/contracts/src/lib.rs`; prove multiple requests use one connection, lend/release payloads round-trip, structured errors survive, Drop closes the owner session, no automatic reconnect or idempotent-lend retry occurs, and the existing one-shot helper is not used for leases, without adding a library target.
  Verify: `cargo test -p hand-contracts && cargo test -p hand --bin hand client::tests`.

- [x] 3.4 Resolve Gate 2 round-1 nits in `crates/hand/src/client.rs`, `crates/daemon/src/discovery.rs`, and `crates/daemon/tests/serve_lease.rs`: make an unstructured daemon error answer finish the lease session consistently with its documented invariant and regression-test later calls, map domain `invalid-request` to the correct top-level summary with malformed/unknown lease request tests, and retain the approved 5-second ambiguous-outcome close-on-error behavior without adding a retry or lease timer.
  Verify: `cargo test -p hand-daemon --test serve_lease && cargo test -p hand --bin hand client::tests && cargo doc --workspace --no-deps --document-private-items`.

- [x] 3.5 Resolve the remaining Gate 2 documentation nit in `crates/hand/src/client.rs` by limiting the session-preserving encode exception to parameter encoding, matching the actual lend/release paths without changing the unreachable whole-request encode behavior or any runtime semantics.
  Verify: `cargo test -p hand --bin hand client::tests && cargo doc --workspace --no-deps --document-private-items`.

## 4. Documentation and integrated acceptance

- [x] 4.1 Update `doc/design.md` and `README.md` with `lent`, the internal lend/release contract and command table, frozen-ring/vendor-output limitation, same-version daemon/CLI deployment with protocol v1, no lend idempotence/timeout/force release, best-effort restart behavior, and `hand daemon stop` as an escape hatch that does not terminate an external tool; remove obsolete statements that `lent` is reserved for a future change without adding a public lease CLI.
  Verify: `rg -q 'channel\.lend' doc/design.md && rg -q 'channel\.release' doc/design.md && rg -qi 'same.version' README.md && rg -q 'hand daemon stop' README.md && rg -qi 'best.effort' doc/design.md && ! rg -q 'lent.*reserved for download' doc/design.md`.

- [x] 4.2 On the connected Linux/WSL2 HAND/CH344, create and run `/tmp/team/add-channel-lease-coder-hardware.sh` using isolated config/runtime/state directories and raw IPC plus an external exclusive opener: prove a successful lend response follows daemon fd closure, the external process can open the returned port, holding it across release leaves daemon recovery offline, closing it allows retry to reach capturing, and disconnecting an owner automatically releases; record actual commands, proof lines, and tested platform without claiming native macOS/Windows.
  Verify: `bash /tmp/team/add-channel-lease-coder-hardware.sh`.

- [x] 4.3 Run the complete formatting, lint, test, rustdoc, diff, and strict-change quality gate after all code, tests, and documentation are complete; preserve all outputs for review and fix only failures within this change's approved boundaries.
  Verify: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets && cargo test --workspace && cargo doc --workspace --no-deps --document-private-items && git diff --check && openspec validate add-channel-lease --strict`.
