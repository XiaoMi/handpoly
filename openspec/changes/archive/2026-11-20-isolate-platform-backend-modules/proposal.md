# Proposal

## Why

Although `hand-daemon` and `hand` already isolate platform behavior behind internal types (`Endpoint`, `Listener`, `Connection`, `RawTerminal`, `Spawned`), the Unix and Windows implementations of those types are interleaved with dozens of `#[cfg(unix)]` and `#[cfg(windows)]` blocks inside 10 shared production files (`endpoint.rs`, `server.rs`, `log.rs`, `identity.rs`, `paths.rs` in `hand-daemon`; `client.rs`, `attach.rs`, `spawn.rs`, `cli.rs`, `download.rs` in `hand`). Isolating the per-platform implementations into dedicated `sys::unix` and `sys::windows` submodules removes `#[cfg]` noise from the upper-layer files and lets platform backends evolve in separate files without merge conflicts or accidental cross-target breakage.

## What Changes

- **Daemon platform module (`crates/daemon/src/sys/{mod,unix,windows}.rs`):**
  - Move the Unix and Windows implementations of `server::{Connection, Listener}`, `log::{platform_state_base, prepare_private_dir_impl, STATE_PATH_FAILURE}`, `identity::{platform_config_home, CONFIG_HOME_FAILURE, CONFIG_HOME_HINT}`, `paths::render`, and `endpoint`'s platform resolution, directory ownership checks, clearing, lock-file opening, `STATE_DIR_HINT`, and Unix `effective_uid`/`SUN_PATH_MAX` into `crates/daemon/src/sys/unix.rs` and `crates/daemon/src/sys/windows.rs`.
  - Keep all public re-exports on `hand_daemon` (`Endpoint`, `EndpointError`, `Listener`, `Connection`, `STATE_DIR_HINT`, and `#[cfg(unix)]` `effective_uid`, `UidFailure`, `SUN_PATH_MAX`) and on `hand_daemon::endpoint` (`#[cfg(unix)] SOCKET_FILE_NAME`) unchanged.
- **CLI platform module (`crates/hand/src/sys/{mod,unix,windows}.rs`):**
  - Move the Unix and Windows implementations of `client::{Connection, connect, read_after_disconnect}`, `attach::RawTerminal` (plus extracting `write_input_from`'s Unix `Shutdown::Write` half-close into `sys::finish_input`), `spawn::{Child, ChildStatus, spawn_child}`, `cli::recorded_hint`, and `download::status_message` into `crates/hand/src/sys/unix.rs` and `crates/hand/src/sys/windows.rs`.
  - Preserve the existing `#[allow(unsafe_code)]` module paths (`spawn::detached`, `console`, and `tests/windows_console.rs`) so the workspace `unsafe_code = "deny"` policy and `doc/design.md` audit boundary remain intact.
- **No behavioral, CLI, wire-protocol, public-API, or specification changes.**

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None: no specification requirement changes. The change sets `skip_specs: true` in `.openspec.yaml` because it is a pure module-structure refactoring with zero changes to externally observable behavior.

## Impact

- `crates/daemon/src/lib.rs`, `crates/daemon/src/sys/{mod,unix,windows}.rs`, and `crates/daemon/src/{endpoint,server,log,identity,paths}.rs`.
- `crates/hand/src/lib.rs`, `crates/hand/src/sys/{mod,unix,windows}.rs`, and `crates/hand/src/{client,attach,spawn,cli,download}.rs`.
- `crates/contracts`, `crates/control-link`, integration tests, and `openspec/specs/*` are untouched.
