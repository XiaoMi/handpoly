# Design

## Context

See `proposal.md` - Why. Three codebase constraints govern how the platform implementations are extracted into dedicated modules:

- **Two crates own OS-specific code.** `hand-daemon` owns endpoint resolution/claiming, the async IPC server listener, state/config directory fallbacks, private directory permissions, and readable path rendering. `hand` owns the blocking IPC client connection, detached daemon spawning, raw terminal/console guards, recorded-endpoint mismatch hints, and programmer exit-status wording. (`hand-contracts` and `hand-control-link` already have zero platform `cfg` blocks.)
- **The three `#[allow(unsafe_code)]` sites are pinned by policy.** Workspace `Cargo.toml` and `doc/design.md` §1.3 explicitly name the three sites allowed to use `unsafe`: `spawn::detached` and `console` in `hand`, plus `tests/windows_console.rs`. Keeping `spawn::detached` in `crates/hand/src/spawn.rs` (widened from `mod detached` to `pub(crate) mod detached` with `pub(crate)` items so `sys/windows.rs` can call it) and `console` (`#[cfg(windows)] #[allow(unsafe_code)] mod console` in `crates/hand/src/lib.rs`) at their existing module paths avoids adding or renaming any `unsafe` allowance site.
- **Public exports and unit tests must stay in place.** External callers and integration tests import `hand_daemon::{Endpoint, EndpointError, Listener, Connection, STATE_DIR_HINT}` and, on Unix, `hand_daemon::{effective_uid, UidFailure, SUN_PATH_MAX}` (and `hand_daemon::endpoint::SOCKET_FILE_NAME` remains public on `endpoint`). Each module's existing `#[cfg(test)]` unit tests remain in their module and continue testing the same functions.

## Goals / Non-Goals

**Goals:**

- Introduce `crates/daemon/src/sys/{mod,unix,windows}.rs` and `crates/hand/src/sys/{mod,unix,windows}.rs` so that Unix and Windows platform implementations live in separate files selected once in `sys/mod.rs`.
- Eliminate all non-test `#[cfg(unix)]`, `#[cfg(windows)]`, and `#[cfg(not(windows))]` attributes from `crates/daemon/src/{server,log,identity,paths}.rs` and `crates/hand/src/{client,attach,cli,download}.rs`, and reduce `endpoint.rs` and `spawn.rs` to their unavoidable item-visibility / error-variant gates.
- Preserve every public signature, error message, hint, wire payload, and unit/integration test without modification to externally observable behavior.

**Non-Goals:**

- Introducing a new workspace crate or dynamic-dispatch `dyn Trait` overhead (compile-time module selection in `sys/mod.rs` has zero runtime cost and needs no cross-crate dependency wiring).
- Moving `spawn::detached` or `console` out of their audited module paths.
- Moving or rewriting the existing `#[cfg(test)]` unit test blocks inside the 10 modules.

## Decisions

### D1. Per-crate `sys/{mod,unix,windows}.rs` module boundary

Both `hand-daemon` (`crates/daemon/src/sys/`) and `hand` (`crates/hand/src/sys/`) gain a `sys` module whose `mod.rs` selects the active platform submodule once:

```rust
#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
```

Each upper-layer module imports the uniform function or type name from `crate::sys` (or re-exports it when part of the crate's public API), so developers working on Linux edit `sys/unix.rs` and developers working on Windows edit `sys/windows.rs` without touching the same file.

*Alternatives considered:* a third workspace crate `hand-sys` shared by `hand-daemon` and `hand`. Rejected: `hand-daemon`'s platform items (async `NamedPipeServer` listener, `EndpointError` constructors, XDG state/config resolution) and `hand`'s platform items (blocking `NamedPipeClient` bridge, `RawTerminal` over `termios`/`console`, `Spawned` over `process_group`/`spawn::detached`) do not overlap, and a separate crate would either force internal error types public or split tightly coupled types like `Endpoint` across crates.

### D2. `hand-daemon` extraction into `crates/daemon/src/sys/{unix,windows}.rs`

- **`server.rs`:** `Connection` and `Listener` (along with `pipe_instance` on Windows) move to `sys/unix.rs` and `sys/windows.rs`. `server.rs` re-exports `pub use crate::sys::{Connection, Listener};`. All non-test `#[cfg(unix)]` and `#[cfg(windows)]` blocks in `server.rs` are removed.
- **`log.rs`:** `platform_state_base() -> Option<PathBuf>`, `prepare_private_dir_impl(path: &Path) -> io::Result<()>` (with `STATE_DIR_MODE = 0o700` on Unix), and `STATE_PATH_FAILURE: &str` move to `sys/unix.rs` and `sys/windows.rs`. All non-test `#[cfg(unix)]` and `#[cfg(windows)]` blocks in `log.rs` are removed.
- **`identity.rs`:** `platform_config_home() -> Option<PathBuf>`, `CONFIG_HOME_FAILURE: &str`, and `CONFIG_HOME_HINT: &str` move to `sys/unix.rs` and `sys/windows.rs`. All non-test `#[cfg(unix)]` and `#[cfg(windows)]` blocks in `identity.rs` are removed.
- **`paths.rs`:** `render(rendered: &str) -> String` moves to `sys/unix.rs` and `sys/windows.rs` as `pub(crate) fn render_readable_path(rendered: &str) -> String`. All non-test `#[cfg(windows)]` and `#[cfg(not(windows))]` blocks in `paths.rs` are removed.
- **`endpoint.rs`:**
  - `Endpoint` holds `pub(crate) dir: PathBuf`, `pub(crate) socket: PathBuf`, and an unconditional `pub(crate) base: Option<PathBuf>` (`None` on Windows), removing field-level `#[cfg]` from `Endpoint`.
  - The platform-specific `impl Endpoint` methods (`resolve`, `in_dir`, `dir`, `base`, `check_directories`, `ensure_dir`, `clear`, plus `for_base` / `for_base_with` on Unix and `for_state_dir` on Windows), `STATE_DIR_HINT`, the Unix-only items (`SOCKET_FILE_NAME`, `RUNTIME_DIR_MODE`, `LOCK_FILE_MODE`, `SUN_PATH_MAX`, `UidFailure`, `effective_uid`, `uid_from_proc`, `uid_from_probe_file`, `expected_socket`, `check_owner`, `ownership_verdict`), and the Windows-only items (`PIPE_PREFIX`, `PIPE_NAME_MAX`, `DIGEST_BASIS_HIGH`, `DIGEST_BASIS_LOW`, `DIGEST_PRIME`, `pipe_name`, `fold`) move to `sys/unix.rs` and `sys/windows.rs`, and `open_lock`'s inline `#[cfg(unix)] options.mode(LOCK_FILE_MODE)` is extracted into `pub(crate) fn set_lock_file_mode(options: &mut OpenOptions)` in `sys/unix.rs` (no-op in `sys/windows.rs`) and called from `open_lock`.
  - `endpoint.rs` re-exports `pub use crate::sys::STATE_DIR_HINT;` and `#[cfg(unix)] pub use crate::sys::{effective_uid, UidFailure, SOCKET_FILE_NAME, SUN_PATH_MAX};` so all external callers and unit tests keep their exact import paths. `EndpointError` retains its per-platform enum variants (`Uid`, `Owner`, `Symlink`, `NotADirectory`, `PathTooLong`, `Clear` on Unix; `NameTooLong` on Windows) and `#[cfg(unix)] pub fn terminator_length` so `warnings = "deny"` sees no unused variants on either target.

### D3. `hand` extraction into `crates/hand/src/sys/{unix,windows}.rs`

- **`client.rs`:** `Connection` (`pub type Connection = UnixStream` in `unix.rs`; `pub struct Connection` plus `ReadHalf`, `WriteHalf`, `Shared`, `BUSY_RETRY`, `ERROR_PIPE_BUSY`, `CLOSED_PIPE_ERRORS`, `is_busy`, `pipe_is_closed`, `runtime()` in `windows.rs`), `connect(path: &Path, budget: Option<Duration>) -> io::Result<Connection>`, and `read_after_disconnect(connection: &Connection) -> bool` move to `sys/unix.rs` and `sys/windows.rs`. `client.rs` re-exports `pub use crate::sys::Connection;`. All non-test `#[cfg(unix)]`, `#[cfg(windows)]`, and `#[cfg(not(windows))]` blocks in `client.rs` are removed.
- **`attach.rs`:** `RawTerminal` (including `spawn_signal_restore` on Unix and `crate::console` / `crate::console_mode` calls on Windows) moves to `sys/unix.rs` and `sys/windows.rs`, and the end-of-input half-close at the tail of `write_input_from` (`#[cfg(unix)] let _ = writer.shutdown(Shutdown::Write);` and its `#[cfg(unix)] use std::net::Shutdown;`) is extracted into a `pub(crate) fn finish_input(writer: &Connection)` helper in `sys/unix.rs` with a no-op in `sys/windows.rs`. All non-test `#[cfg(unix)]` and `#[cfg(windows)]` blocks in `attach.rs` are removed.
- **`spawn.rs`:** `Child`, `ChildStatus`, `spawn_child(exe: &Path, log: &Path) -> io::Result<Child>`, and the test-only `exited_status` helper (`i32` parameter on Unix, `u32` on Windows) move to `sys/unix.rs` and `sys/windows.rs`. `#[cfg(windows)] #[allow(unsafe_code)] mod detached` remains in `spawn.rs` (widened to `pub(crate) mod detached` with `pub(crate)` items) so the audited `spawn::detached` module path named in `Cargo.toml` and `doc/design.md` is unchanged, while `Spawned` and the readiness wait in `spawn.rs` have zero `#[cfg(unix)]` or `#[cfg(windows)]` attributes.
- **`cli.rs` and `download.rs`:** `recorded_hint(recorded: &Path) -> String` (and `recorded_base` on Unix) moves from `cli.rs` into `sys/unix.rs` and `sys/windows.rs`; `status_message(program: &str, status: &ExitStatus) -> String` moves from `download.rs` into `sys/unix.rs` and `sys/windows.rs`. Both `cli.rs` and `download.rs` have zero non-test `#[cfg(unix)]` or `#[cfg(windows)]` attributes.

## Risks / Trade-offs

- **Unused-import or dead-code warnings under `warnings = "deny"` on either target when moving items across modules.** → Verify both the Linux host target (`cargo clippy --workspace --all-targets -- -D warnings`) and the Windows target (`cargo clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings`) after each crate's extraction.
- **Private helper visibility for unit tests in `endpoint.rs`, `cli.rs`, `download.rs`, and `spawn.rs`.** → Re-export or import the moved helpers (`check_owner`, `ownership_verdict`, `for_base`, `recorded_hint`, `status_message`, `exited_status`) from `crate::sys` inside the module or its `#[cfg(test)]` block so no unit test changes its assertions.
