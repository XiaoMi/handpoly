# Tasks

## 1. Contract types and Python literal rendering (`hand-contracts`)

- [x] 1.1 In `crates/contracts/src/device.rs` (and re-export in `crates/contracts/src/lib.rs`), add `CallArg` (`Null`, `Bool(bool)`, `Int(i64)`, `Float(f64)`, `Str(String)`), `CallArg::render_python` and `render_call_expression(function, args)`, and add `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub args: Vec<CallArg>` to `DeviceRunParams`, rejecting JSON arrays and objects in `args` at decode time. Add unit tests in `crates/contracts/src/device.rs` covering omitted empty `args`, scalar `args` round-trip, non-scalar decode rejection, and Python literal/call-expression rendering (including single quotes, backslashes, `\n`/`\r`/`\t`, and raw-REPL control bytes `\x01`..`\x04`). Verify: `cargo test -p hand-contracts`

## 2. Daemon REPL and `device.run` execution (`hand-daemon`)

- [x] 2.1 Thread `args: &[CallArg]` through `ReplBackend::call` and `Framed::call_turn` in `crates/daemon/src/repl.rs` (using `render_call_expression(function, args)`), `Turn::Call` and `ControlManager::call` in `crates/daemon/src/control.rs`, and `device_run` in `crates/daemon/src/server.rs`. Extend unit tests in `crates/daemon/src/repl.rs` and `crates/daemon/src/control.rs` and integration tests in `crates/daemon/tests/serve_control.rs` to verify parameterized call expressions (`configure(1, True, -0.5, None, 'dfu')`), control-byte escaping, board `TypeError` traceback reporting with preserved script digest, and `invalid-request` rejection of non-scalar `args`. Verify: `cargo test -p hand-daemon`

## 3. CLI argument parsing, old-daemon fallback and documentation (`hand`)

- [x] 3.1 Implement `call_arg` (the 8-step frozen scalar ladder) and add positional `args: Vec<CallArg>` with `allow_negative_numbers = true` to `Command::Call` in `crates/hand/src/cli.rs`; pass `args: Vec::new()` in `LeaseSession::run` (`crates/hand/src/client.rs`); forward `args` in `crates/hand/src/call.rs` and map `ErrorKind::InvalidRequest` when `!args.is_empty()` to `ErrorKind::IpcUnavailable` naming `device.run` with the restart hint. Add unit tests for the scalar ladder in `crates/hand/src/cli.rs` and integration tests in `crates/hand/tests/cli_shape.rs` and `crates/hand/tests/call.rs` covering positional `args`, negative decimal numbers without `--`, hyphenated strings and `-1e-3` after `--`, exit-2 rejections on malformed leading quotes and unknown flags before any endpoint is created, and old-daemon `invalid-request` mapping. Verify: `cargo test -p hand --lib && cargo test -p hand --test cli_shape --test call`
- [x] 3.2 Update `crates/hand/src/skill.md`, `README.md`, `doc/design.md`, `crates/hand/tests/skill_manual.rs` and `crates/hand/tests/windows_skill.rs` to document `hand call <FUNCTION> [ARGS]... [--device <DEVICE>] [--json]`, the scalar ladder, `--` for flag-like arguments, and the per-shell quoting rules for explicit string literals across POSIX and Windows shells. Verify: `cargo test -p hand --test skill_manual --test windows_skill`

## 4. Workspace verification

- [x] 4.1 Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo doc --workspace --no-deps --document-private-items` across the workspace. Verify: all four commands exit `0`.
