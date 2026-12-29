# Proposal

## Why

The production daemon and CLI already speak JSON-RPC over both Unix domain sockets and Windows named pipes (`hand_daemon::server::Listener` and `hand::client::Connection`), yet the two shared integration test harnesses (`crates/daemon/tests/common/mod.rs` and `crates/hand/tests/common/mod.rs`) still hardcode `tokio::net::UnixStream` and `std::os::unix::net::UnixListener`. As a result, 17 platform-neutral business integration test suites (`serve`, `serve_channel`, `serve_control`, `serve_device`, `serve_lease`, `env_paths`, `call`, `plugin_info`, `plugin_check`, `cli_shape`, `output_modes`, `daemon_status_stop`, `foreground`, `device_status`, `device_list`, `device_setup`, and `channel_commands`) carry `#![cfg(unix)]` at the top of the file, preventing upper-layer features from being developed and verified with a single shared test suite across Linux/macOS and Windows.

## What Changes

- **Cross-platform daemon test client (`crates/daemon/tests/common/mod.rs`):** `common::Client` connects over a Unix domain socket on Unix and over a local named pipe (`NamedPipeClient`, with `ERROR_PIPE_BUSY` retry and Windows pipe-disconnect error classification) on Windows, and exposes `into_parts()` so concurrent reader/writer tests do not name `tokio::net::UnixStream`.
- **Enable the daemon integration test suites on Windows:** Remove `#![cfg(unix)]` from `serve.rs`, `serve_channel.rs`, `serve_control.rs`, `serve_device.rs`, `serve_lease.rs`, and `env_paths.rs`, replacing the two remaining direct `UnixStream::connect` calls in `serve_channel.rs` and `serve_lease.rs` with `common::Client`. `path_limit.rs` stays `#![cfg(unix)]` because `SUN_PATH_MAX` is a Unix `sockaddr_un` constant.
- **Cross-platform CLI sandbox and stand-in servers (`crates/hand/tests/common/mod.rs`):**
  - `Sandbox` resolves its endpoint per platform (`Endpoint::in_dir(&self.runtime)` on Unix, `Endpoint::in_dir(self.state.join("hand"))` on Windows), reports whether the endpoint or state artifacts exist on both platforms, and gates `/proc` process-table inspection to Unix.
  - `StandIn`, `ControlStandIn`, and `ChannelStandIn` in `channel_commands.rs` accept connections over a Unix domain socket on Unix and over a Windows named pipe (`NamedPipeServer` with an armed instance) on Windows, so no CLI command test has to bind `std::os::unix::net::UnixListener` directly.
- **Enable the CLI business integration test suites on Windows:** Remove `#![cfg(unix)]` from `call.rs`, `plugin_info.rs`, `plugin_check.rs`, `cli_shape.rs`, `output_modes.rs`, `daemon_status_stop.rs`, `foreground.rs`, `device_status.rs`, `device_list.rs`, `device_setup.rs`, and `channel_commands.rs`. Gate only the four individual test cases (and their Unix-only helpers/imports) inside `plugin_check.rs`, `device_list.rs`, `device_setup.rs`, and `channel_commands.rs` that specifically depend on Unix symlinks, `XDG_RUNTIME_DIR` mismatch hints, `0o555` mode bits, or `mkfifo` FIFO open semantics.
- **No production runtime, CLI surface, wire protocol, or specification changes.**

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None: no specification requirement changes. The change sets `skip_specs: true` in `.openspec.yaml` because it only upgrades the integration test harnesses and enables existing business test suites on Windows without altering any externally observable behavior.

## Impact

- `crates/daemon/tests/common/mod.rs` and `crates/daemon/tests/{serve,serve_channel,serve_control,serve_device,serve_lease,env_paths}.rs`.
- `crates/hand/tests/common/mod.rs` and `crates/hand/tests/{call,plugin_info,plugin_check,cli_shape,output_modes,daemon_status_stop,foreground,device_status,device_list,device_setup,channel_commands}.rs`.
- Production crates (`crates/contracts`, `crates/control-link`, `crates/daemon/src`, `crates/hand/src`) and specifications (`openspec/specs/*`) are untouched.
