# Tasks

Every task carries a runnable `Verify:` line. A task is done only with its command's exit code and proof lines in the report.

Host scope: the implementation runs on a Linux host whose native toolchain is `x86_64-unknown-linux-gnu` and which also carries the `x86_64-pc-windows-msvc` target for cross-target `cargo clippy --all-targets` type-checking. Native Windows test execution belongs to `## Human-owned verification` at the end, and its absence on this Linux host never blocks a task or a gate here.

## 1. Daemon Integration Test Harness (`crates/daemon/tests`)

- [x] 1.1 Update `crates/daemon/tests/common/mod.rs` so `Client` wraps `tokio::io::split` over a platform stream (`tokio::net::UnixStream` on Unix, `tokio::net::windows::named_pipe::NamedPipeClient` with `ERROR_PIPE_BUSY` retry and Windows pipe-disconnect EOF mapping on Windows) and exposes `into_parts()`. Verify: `cargo test -p hand-daemon --tests --no-run && cargo clippy --target x86_64-pc-windows-msvc -p hand-daemon --all-targets -- -D warnings` exits 0.
- [x] 1.2 Remove `#![cfg(unix)]` from `crates/daemon/tests/serve.rs`, `serve_device.rs`, `serve_control.rs`, and `env_paths.rs`, and replace the direct `UnixStream::connect` calls in `serve_channel.rs` and `serve_lease.rs` with `common::Client` while removing `#![cfg(unix)]` from both files. Verify: `TMPDIR=/tmp cargo test -p hand-daemon --test serve --test serve_device --test serve_control --test serve_channel --test serve_lease --test env_paths && cargo clippy --target x86_64-pc-windows-msvc -p hand-daemon --all-targets -- -D warnings` exits 0.

## 2. CLI Integration Test Harness (`crates/hand/tests/common`)

- [x] 2.1 Update `Sandbox` in `crates/hand/tests/common/mod.rs` with platform-aware `endpoint()`, `socket_path_or_resolved()`, `socket_path()` (using `self.status()["running"] == serde_json::Value::Bool(true)` on Windows instead of `std::fs::metadata`), and `runtime_entries()` (checking `self.runtime` on Unix and `self.state` on Windows), and gate `/proc`-based `live_daemons_for_state` / `kill_live_daemons` and `is_root()` to Unix. Verify: `cargo test -p hand --tests --no-run && cargo clippy --target x86_64-pc-windows-msvc -p hand --all-targets -- -D warnings` exits 0.
- [x] 2.2 Replace the `std::os::unix::net::UnixListener` loops in `StandIn` and `ControlStandIn` (`crates/hand/tests/common/mod.rs`) with a cross-platform `hand_daemon::Listener` accept loop running on a single-threaded Tokio runtime that cleans up its socket file on Unix when dropped. Verify: `TMPDIR=/tmp cargo test -p hand --test call --test plugin_info --test output_modes --test download && cargo clippy --target x86_64-pc-windows-msvc -p hand --all-targets -- -D warnings` exits 0.

## 3. Enable CLI Integration Suites Across Platforms (`crates/hand/tests`)

- [x] 3.1 Remove `#![cfg(unix)]` from `crates/hand/tests/call.rs`, `plugin_info.rs`, `cli_shape.rs`, `output_modes.rs`, `daemon_status_stop.rs`, `foreground.rs`, and `device_status.rs`. Verify: `TMPDIR=/tmp cargo test -p hand --test call --test plugin_info --test cli_shape --test output_modes --test daemon_status_stop --test foreground --test device_status && cargo clippy --target x86_64-pc-windows-msvc -p hand --all-targets -- -D warnings` exits 0.
- [x] 3.2 Remove `#![cfg(unix)]` from `crates/hand/tests/plugin_check.rs`, `device_list.rs`, and `device_setup.rs`, gating `a_parent_component_across_a_symlink_is_not_rewritten` in `plugin_check.rs`, `uid_dir` and `device_list_lazy_refuses_a_daemon_answering_elsewhere` in `device_list.rs`, and `a_local_write_failure_after_a_confirmed_publish_is_config_invalid` (plus its `PermissionsExt` and `is_root` imports) in `device_setup.rs` with `#[cfg(unix)]`, using a host-appropriate absolute image path in `plugin_check.rs`'s `a_broken_download_block_fails_both_modes`, and removing the redundant manual socket removal in `device_setup.rs`. Verify: `TMPDIR=/tmp cargo test -p hand --test plugin_check --test device_list --test device_setup && cargo clippy --target x86_64-pc-windows-msvc -p hand --all-targets -- -D warnings` exits 0.
- [x] 3.3 Replace the direct `std::os::unix::net::UnixListener` in `crates/hand/tests/channel_commands.rs`'s `ChannelStandIn` with the cross-platform `hand_daemon::Listener` loop, gate `channel_set_reports_a_file_changed_during_the_write` (`mkfifo` FIFO open handshake, plus the imports it alone uses after replacing `serve_one`, such as `std::io::Write` and `std::process::Stdio`) with `#[cfg(unix)]`, and remove `#![cfg(unix)]` from `channel_commands.rs`. Verify: `TMPDIR=/tmp cargo test -p hand --test channel_commands && cargo clippy --target x86_64-pc-windows-msvc -p hand --all-targets -- -D warnings` exits 0.

## 4. Workspace Verification

- [x] 4.1 Run workspace lint, cross-target Windows clippy, test, and doc gates on this host, and name the tests gated by `cfg(unix)` / `cfg(windows)` with their reasons. Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings && TMPDIR=/tmp cargo test --workspace && RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items && openspec validate unify-cross-platform-test-harness --strict && openspec validate --all --strict` exits 0.

## Human-owned verification

- Windows host: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo doc --workspace --no-deps --document-private-items` on a Windows machine after the change is reachable there. Not runnable on this Linux host.
