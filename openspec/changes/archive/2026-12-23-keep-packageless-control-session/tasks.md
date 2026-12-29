# Tasks

Run every command from the repository root. Implementation is confined to
`host/crates/daemon/src/control/mod.rs`, `host/crates/daemon/src/control/tests.rs` and
`host/crates/daemon/tests/serve_control/warm.rs`; no other file is edited. Rust carries no
non-rustdoc comments: rationale is in `design.md`, and a test's scenario is the rustdoc on its
function. No `git` write of any kind. A test outside those three files that this change breaks is
reported to the lead as a spec gap and left alone, never repaired by editing a file outside the
boundary.

## 1. A board-answered read error keeps the session

- [x] 1.1 In `host/crates/daemon/src/control/mod.rs`, make `serve`'s `Turn::Read` arm answer `Err(error)` and return `failed = false` when `error.kind.is_some()`, keeping `failed = true` for `error.kind.is_none()` and `false` on `Ok`. Give `Control::answer` a `fatal: impl FnOnce(&E) -> bool` parameter that decides whether an error forgets the session; `read` passes `|error: &ReadError| error.kind.is_none()`, and `ping`, `provision`, `describe` and every `stream_*` caller pass `|_| true`. Keep the `SESSION_ENDED` answer for a dropped reply channel fatal, and leave `enqueue`'s send-failure recovery, `session()`'s closed-command check, `Turn::Describe`, `Turn::Provision` failure handling, `Turn::Call` / `Turn::Warm`, `serve_stream_turn` and `next_turn` unchanged. Verify: `cargo fmt --check` and `cargo clippy -p hand-daemon --all-targets -- -D warnings`.
- [x] 1.2 In `host/crates/daemon/src/control/tests.rs`, replace `control_read_reports_the_boards_kind_and_forgets_the_session` with a case where a read answered `path-unknown` reports the board's kind, drops nothing and keeps the session for the next read (`drops == 0`, `opens == 1`); add a case where a read answered another board kind such as `malformed-frame` also keeps the session; and keep or migrate a case where a read that fails without a board answer drops the session and the next read opens a new one. Update the rustdoc on the affected cases and register them in the `control_read_reports_failures` list. Verify: `TMPDIR=/tmp cargo test -p hand-daemon --lib control::tests::control_read_reports_failures` and `TMPDIR=/tmp cargo test -p hand-daemon --test serve_control device_read`.

## 2. One package judgment per session

- [x] 2.1 In `host/crates/daemon/src/control/mod.rs`, add `package_judged: AtomicBool` to `Session`, false for every new session, and pass it into the worker through `SessionRefs`. Set it in `serve` before the reply is sent: on `Turn::Read` `Ok` with `path == PACKAGE_PATH` beside the existing `store_fenced` cache write, on `Turn::Read` `Err` with `path == PACKAGE_PATH` and `error.is_path_unknown()`, and on `Turn::Provision` `Ok` with `path == PACKAGE_PATH`. Rewrite `package_needs_fill` to read the session under the single `sessions` lock and return true only when the session is missing, its port differs, `commands.is_closed()` or `!package_judged`, without consulting `packages`. Leave `CachedPackage`, `Control::package`, `Control::read`, `store_fenced`, `with_live_session` and the session-replacement rules unchanged. Verify: `cargo fmt --check` and `cargo clippy -p hand-daemon --all-targets -- -D warnings`.
- [x] 2.2 In `host/crates/daemon/src/control/tests.rs`, cover the judgment: repeated `package_needs_fill` calls after a `path-unknown` answer issue no further `fs.get` while an explicit `read` still reads the board; a board-answered error that is not `path-unknown` leaves `package_needs_fill` true and a transport failure leaves the next session to judge again; a `Turn::Provision` that publishes `PACKAGE_PATH` on a session that has not read makes `package_needs_fill` false with no extra `fs.get`; and a late answer from a replaced session cannot judge its replacement. Keep `control_a_failed_read_leaves_the_cached_entry_alone` passing and add its `drops == 0` assertion, and update the rustdoc on the cases whose behavior changed. Verify: `TMPDIR=/tmp cargo test -p hand-daemon --lib control::tests::control_the_package_cache_follows_the_session` and `TMPDIR=/tmp cargo test -p hand-daemon --lib`.

## 3. The sweep asks a package-less board once

- [x] 3.1 In `host/crates/daemon/tests/serve_control/warm.rs`, strengthen `a_warm_up_with_no_board_package_leaves_the_call_to_report_it` so that after the fill and further sweeps and requests the board shows `gets == 1`, `opens == 1` and `drops == 0`, while the call still reports that nothing is published and no script is delivered. Leave `a_warm_ups_failed_control_read_leaves_the_session_for_the_next_request` and every other case in the file unchanged. Verify: `TMPDIR=/tmp cargo test -p hand-daemon --test serve_control a_warm_up_that_cannot_deliver_leaves_the_next_request_to_report` and `TMPDIR=/tmp cargo test -p hand-daemon --test serve_control`.

## 4. Gates and truthful verification report

- [x] 4.1 Run the repository host gates from the repository root on this host. Windows execution is unavailable here and stays unverified; no `cfg`-gated gap is introduced. Verify: `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings` and `TMPDIR=/tmp cargo test --workspace` and `cargo doc --workspace --no-deps --document-private-items`.
- [x] 4.2 Confirm the diff touches only the three boundary files and carries no non-rustdoc comment, and report the checkout, host, exact commands and outcomes, including any unverified check. Verify: `openspec validate "keep-packageless-control-session" --strict` and `git status --short` and `git diff --stat`.

## Workflow follow-up

- Board verification on a package-less board is the lead's, after archive and commit: the control port must stop reopening at about 1 Hz and `repl:0` attachment must stay stable.
- Archive and commit are the lead's alone, on the human's explicit instruction.
