# Design

## Context

See `proposal.md` - Why. Two constraints shape how the test harnesses can be unified without touching production code:

- **The production IPC seam already exists on both platforms.** `hand_daemon` already exports `Endpoint`, `Listener`, and `Connection` (`tokio::net::UnixListener`/`UnixStream` on Unix, `NamedPipeServer` with one armed instance on Windows). However, `crates/daemon/tests/common/mod.rs` and `crates/hand/tests/common/mod.rs` predated Windows support and still use `tokio::net::UnixStream` and `std::os::unix::net::UnixListener` directly.
- **Endpoint resolution in a sandbox differs by platform by specification.** When `Sandbox` sets `XDG_RUNTIME_DIR`, `XDG_STATE_HOME`, and `HOME`, the CLI resolves its endpoint from `XDG_RUNTIME_DIR` on Unix (`<runtime>/hand-<uid>/daemon.sock`) and from the daemon state directory on Windows (`\\.\pipe\hand-<32-hex>` derived from `<state>/hand`). Any test harness that stands in for the daemon or inspects the sandbox's endpoint must resolve the endpoint the same way the CLI under test does.

## Goals / Non-Goals

**Goals:**

- Make `crates/daemon/tests/common/mod.rs` and `crates/hand/tests/common/mod.rs` compile and run on both Unix and Windows without changing any test's assertions on wire payloads, error kinds, or CLI output.
- Remove `#![cfg(unix)]` from the 6 platform-neutral daemon integration test suites and the 11 platform-neutral CLI integration test suites so they run under `cargo test --workspace` on both Linux/macOS and Windows.
- Keep genuinely platform-specific test suites and individual test cases explicitly gated (`#[cfg(unix)]` / `#[cfg(windows)]`) with clear rationale.

**Non-Goals:**

- Refactoring `#[cfg(unix)]` / `#[cfg(windows)]` modules inside `crates/daemon/src` or `crates/hand/src` (deferred to the second change).
- Converting `crates/hand/tests/download.rs` (which scripts `/bin/sh -c` as its fake programmer across 20+ cases) or merging the platform-specific terminal/daemon suites (`channel_attach_raw.rs` vs `windows_console.rs`, `daemon_start.rs`/`lock_claim.rs`/`recovery.rs` vs `windows_daemon.rs`).
- Modifying any production code, wire contract, or OpenSpec capability specification.

## Decisions

### D1. Cross-platform async `Client` in `crates/daemon/tests/common/mod.rs`

`common::Client` replaces `tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf}` with `tokio::io::{ReadHalf<ClientStream>, WriteHalf<ClientStream>}` created via `tokio::io::split`:

- On Unix, `ClientStream` is `tokio::net::UnixStream`, connected via `UnixStream::connect(endpoint.socket_path())`.
- On Windows, `ClientStream` is `tokio::net::windows::named_pipe::NamedPipeClient`, opened via `ClientOptions::new().open(endpoint.socket_path())`. When multiple test clients connect back-to-back, the server can be in the brief gap between accepting an armed pipe instance and creating the next one, which causes `open` to return `ERROR_PIPE_BUSY` (OS error `231`). `Client::connect` retries `ERROR_PIPE_BUSY` with a short backoff (1 ms up to 5 s), matching the production client and `windows_slow_dispatch.rs`.
- On Windows, a peer closing a named pipe is reported to a pending read as `ERROR_BROKEN_PIPE` (`109`), `ERROR_NO_DATA` (`232`), or `ERROR_PIPE_NOT_CONNECTED` (`233`). A shared `read_line` helper inside `common::Client` maps those disconnect errors to `Ok(0)` across `read`, `read_json`, `read_optional`, and `closes_within` so every line read sees the same EOF as on Unix.
- `Client` gains `into_parts(self) -> (BufReader<ReadHalf<ClientStream>>, WriteHalf<ClientStream>)` so `serve_channel.rs`'s `input_end_is_not_starved_by_a_writing_client` can read and write concurrently without calling `tokio::net::UnixStream::connect` directly, and its reader treats `io::ErrorKind::BrokenPipe` and the Windows pipe-disconnect codes the same way it treats `io::ErrorKind::ConnectionReset` on Unix.
- In `serve_lease.rs`, `lend_then_exit` uses `Client` (or a cross-platform connect helper) and drops the connection after receiving the lease token instead of opening `std::os::unix::net::UnixStream` directly.
*Alternatives considered:* wrapping `hand::client::Connection` in `daemon/tests/common`. Rejected: `hand` depends on `hand-daemon`, not the reverse, so `hand-daemon`'s tests cannot import `hand`.

### D2. Cross-platform `Sandbox` endpoint and artifact inspection in `crates/hand/tests/common/mod.rs`

`Sandbox` keeps its public methods (`endpoint`, `socket_path_or_resolved`, `socket_path`, `runtime_entries`, `state_dir`, `log_path`) with platform-aligned semantics:

- `Sandbox::endpoint(&self) -> Endpoint` resolves `Endpoint::in_dir(&self.runtime)` on Unix and `Endpoint::in_dir(self.state.join("hand"))` on Windows, matching how the spawned `hand` binary resolves its endpoint from the sandbox environment.
- `Sandbox::socket_path_or_resolved(&self) -> PathBuf` returns `self.endpoint().socket_path().to_path_buf()` on both platforms.
- `Sandbox::socket_path(&self) -> Option<PathBuf>` checks whether the endpoint is currently published: on Unix, whether the `daemon.sock` file exists under `self.runtime`; on Windows, whether `self.status()["running"] == serde_json::Value::Bool(true)` (using the CLI's own `daemon status --json` probe rather than `std::fs::metadata`, which on Windows opens a pipe instance via `CreateFileW` without speaking the protocol).
- `Sandbox::runtime_entries(&self) -> Vec<PathBuf>` checks `self.runtime` on Unix and `self.state` on Windows. Every test that asserts `sandbox.runtime_entries().is_empty()` is proving that a locally rejected command neither started a daemon nor created an endpoint directory; checking `self.state` on Windows proves the exact same invariant where the Windows daemon puts its lock, endpoint record, and log.
- `live_daemons_for_state`, `kill_live_daemons`, `live_daemons`, `wait_no_live_daemons`, and `is_root` (which walk `/proc`, invoke `kill -9`, or query the Unix effective UID) are gated with `#[cfg(unix)]`; on Windows `self.stop()` (`hand daemon stop --json`) terminates any live sandbox daemon.

*Alternatives considered:* changing every test file to call a new assertion method instead of `runtime_entries().is_empty()`. Rejected: keeping `runtime_entries()` and `socket_path()` working across both platforms avoids noisy edits across 11 test files.

### D3. Stand-in servers in `crates/hand/tests` drive `hand_daemon::Listener` over a background Tokio runtime

`StandIn` and `ControlStandIn` in `crates/hand/tests/common/mod.rs`, as well as `ChannelStandIn` in `crates/hand/tests/channel_commands.rs`, currently bind `std::os::unix::net::UnixListener` in non-blocking mode and poll `accept()` with a 2 ms sleep.

Instead of writing a second named-pipe server wrapper in `tests/common`, the stand-ins reuse `hand_daemon::{Endpoint, Listener, Connection}`:

- Before spawning the stand-in thread, `endpoint.ensure_dir()` prepares the runtime directory on Unix (and is a no-op on Windows), and any stale socket file at `endpoint.socket_path()` is removed on Unix.
- The spawned thread creates a single-threaded Tokio runtime (`Builder::new_current_thread().enable_all()`), binds `Listener::bind(endpoint.socket_path())` inside the runtime, signals a readiness channel so `start(...)` returns only after the socket or first pipe instance is bound and armed, and loops accepting `Connection`s until a stop signal fires.
- Each accepted `Connection` is served with `tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader}` (split with `tokio::io::split`), reading newline-delimited JSON-RPC requests and writing scripted responses until EOF, pipe disconnect (`109`/`232`/`233`), or the stop signal.
- On `Drop`, the stand-in signals stop, joins the thread (which aborts any in-flight connection tasks and drops the `Listener`), and on Unix removes its socket file. Removing the stand-in socket on `Drop` aligns Unix with Windows (where dropping the last `NamedPipeServer` removes the pipe name) and eliminates the manual `std::fs::remove_file(&socket)` workaround in `device_setup.rs`.
- `ChannelStandIn` in `crates/hand/tests/channel_commands.rs` is built on the same `hand_daemon::Listener` loop, replacing its direct `UnixListener`.

*Alternatives considered:* keeping blocking `std::os::unix::net::UnixListener` on Unix and only using Tokio on Windows. Rejected: running the same `hand_daemon::Listener` loop on both platforms deletes `#[cfg]` branches from the stand-ins and exercises one code path everywhere.

### D4. Granular `#[cfg(unix)]` on the four OS-specific test cases inside shared suites

Rather than leaving entire test files gated behind `#![cfg(unix)]` because of one test function:

- `crates/hand/tests/plugin_check.rs`:
  - `a_parent_component_across_a_symlink_is_not_rewritten` uses `std::os::unix::fs::symlink` and carries `#[cfg(unix)]` on that function alone.
  - In `a_broken_download_block_fails_both_modes`, the `"absolute-image"` case uses `"/tmp/app.bin"` on Unix and `r"C:\tmp\app.bin"` on Windows because `Path::is_absolute` requires a drive or UNC root on Windows (matching the existing `ABSOLUTE_IMAGE` constant in `crates/daemon/src/plugin.rs`).
- `crates/hand/tests/device_list.rs`:
  - `device_list_lazy_refuses_a_daemon_answering_elsewhere` and its `uid_dir` helper test `XDG_RUNTIME_DIR` mismatch hints and call `hand_daemon::effective_uid()`, which is a Unix-only contract (Windows ignores `XDG_RUNTIME_DIR` and derives the pipe from the state directory, covered in `windows_daemon.rs`); both carry `#[cfg(unix)]`.
- `crates/hand/tests/device_setup.rs`:
  - `a_local_write_failure_after_a_confirmed_publish_is_config_invalid` uses `std::os::unix::fs::PermissionsExt` (`Permissions::from_mode(0o555)`) and `common::is_root()` to force a directory write failure; that test function carries `#[cfg(unix)]` and scopes the `PermissionsExt` and `is_root` imports to Unix.
- `crates/hand/tests/channel_commands.rs`:
  - `channel_set_reports_a_file_changed_during_the_write` spawns `mkfifo` and relies on POSIX FIFO blocking-open semantics to deterministically pause the CLI mid-directory-scan. Windows has no `mkfifo` or filesystem-entry FIFO open handshake, so that test function carries `#[cfg(unix)]` and scopes the imports it alone uses (`std::io::Write`, `std::process::Stdio`, `std::time::Duration`, or any import orphaned by replacing `serve_one`) to Unix (a Windows-specific concurrent-modification handshake is deferred; the daemon-side warning logic is already platform-neutral and covered in `serve_channel.rs`).

## Risks / Trade-offs

- **Windows named-pipe connection churn in large suites (`serve_control.rs` has 78 cases).** Rapidly connecting and dropping pipes can hit `ERROR_PIPE_BUSY` if the server has not yet armed the next instance. → `Client::connect` retries `ERROR_PIPE_BUSY` with a 1 ms sleep up to 5 s, and each test case uses its own `Scratch` directory (and therefore its own distinct pipe name).
- **Stand-in shutdown hanging if a connection task holds a pipe instance open.** If a spawned connection task in `ControlStandIn` outlives the accept loop, Windows keeps the pipe name alive until that instance drops. → `ControlStandIn` tracks spawned connection tasks in a `tokio::task::JoinSet`, aborts them when the stop signal fires, awaits their termination, and drops `Listener` before the thread exits.
- **`Sandbox::runtime_entries()` checking `self.state` on Windows.** If a test wrote its own scratch files into `sandbox.state` before asserting `runtime_entries().is_empty()`, the assertion would fail on Windows. → Inspected all call sites across `crates/hand/tests/`: tests put scratch config/plugin files under `sandbox.root()`, never under `sandbox.state`.
