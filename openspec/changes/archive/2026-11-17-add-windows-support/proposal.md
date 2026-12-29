# Proposal

## Why

The HAND host tooling is written as if every host were a Unix machine: the workspace does not compile on Windows at all (18 errors in `endpoint.rs` alone, plus `log.rs`, `server.rs`, `spawn.rs`, `attach.rs`, `client.rs` and every integration test), because the CLI↔daemon transport is a Unix domain socket, terminal raw mode is termios, signals are `signal_hook`, and configuration, state and endpoint paths are XDG-only. `doc/design.md` already commits to Windows as a supported host (a detached spawn, `LockFileEx`, a named-pipe endpoint), so the implementation is behind its own design rather than the design being wrong.

## What Changes

- **The workspace builds and tests on Windows.** `cargo check`, `clippy --all-targets` and `cargo test` pass for `x86_64-pc-windows-msvc` with the workspace's `warnings = "deny"` intact, and `unsafe_code` denied everywhere outside the one audited Windows spawn module this change has to add. Unix-only code moves behind a `cfg(unix)` / `cfg(windows)` seam instead of being deleted.
- **One IPC transport seam, two platforms.** The CLI and the daemon exchange the same newline-delimited JSON-RPC 2.0 bytes either over a Unix domain socket (Unix) or over a local named pipe (Windows). Protocol version, method names, payload shapes and error kinds are unchanged.
- **The Windows endpoint is derived from the daemon state directory** (`\\.\pipe\...` name), so "one daemon per state directory" still holds, two state directories still yield two daemons, and `XDG_RUNTIME_DIR` cannot name a second endpoint the way it can on Unix.
- **Endpoint isolation and limits are stated per platform**: Unix keeps the private `hand-<uid>` directory, its ownership checks and its `sun_path` limit; Windows relies on the named pipe's default security descriptor (the creating user plus administrators) and per-user directories, and checks the pipe-name length instead. Failures keep the `ipc-unavailable` kind.
- **Connect results keep their meaning on Windows**: "no daemon" (pipe absent) is distinct from "cannot talk to it" (all instances busy past the wait, access denied), so `daemon status`, lazy start and `daemon stop` behave as specified rather than spawning duplicates or claiming a daemon that is there.
- **Paths gain Windows defaults, XDG still wins.** Configuration resolves to `%APPDATA%\hand\devices` and state (log, lock) to `%LOCALAPPDATA%\hand` when no `XDG_*` variable is set; `XDG_CONFIG_HOME`/`XDG_STATE_HOME`/`HOME` keep their current meaning on every platform.
- **A detached daemon detaches the way its platform does**: own process group on Unix (unchanged); on Windows its own `CreateProcessW` transaction - `DETACHED_PROCESS` plus a handle list naming only `NUL` and the log - because the caller's captured stdout must not be inherited, with stderr appended to the log in both cases; the exclusive lock stays `std::fs::File::try_lock`, which is what `design.md` already specifies.
- **Download and diagnostics wording follow the platform**: a programmer that dies of a signal is a Unix fact, so Windows reports the exit status it has instead of referring to an unraisable signal.
- **A board port is opened the same way on both platforms.** The control-link port and the REPL port are opened 115200 8N1 with no flow control *and with DTR asserted*, which the Unix terminal layer already did on open and Windows leaves low unless the host asks. Without it a board whose USB stack treats an unasserted DTR as a disconnected channel answers on Linux and stays silent on Windows - measured on the bench, on both ports.
- **Out of scope, deferred to a later change (deliberate):** `channel attach` on Windows does not enter a raw console mode, install console-control-event handlers, or run an escape prefix. Stdin reaches the channel byte-exact - the same rule the CLI already applies to piped stdin on Unix - so `Ctrl-A` is ordinary data and the attachment ends when stdin ends or the daemon closes it. `doc/design.md` and the channel spec state this limitation explicitly rather than pretending parity; Unix behaviour is untouched.
- **No breaking changes to the CLI surface, JSON shapes, methods, error kinds, protocol version or board-side protocol.**

## Capabilities

### New Capabilities

None. Platform adaptation changes where existing capabilities already state their paths, endpoints and transport, so it belongs to those capabilities rather than to a new one.

### Modified Capabilities

- `ipc-protocol`: endpoint location becomes platform-specific (Unix socket or Windows named pipe derived from the state directory), with per-platform privacy limits, and with connect outcomes that keep "no daemon" distinct from "unusable transport".
- `daemon-lifecycle`: state directory and log path gain a Windows default, the detached spawn and the leftover-endpoint rules become platform-specific, and the "answers elsewhere" guidance stops assuming `XDG_RUNTIME_DIR` is what the endpoint follows.
- `device-management`: the identity configuration directory gains a Windows default under `%APPDATA%` while keeping the XDG precedence.
- `channel-management`: the raw-terminal requirement is scoped to Unix and paired with the Windows behaviour this change delivers, so the deferred console mode is a documented contract rather than an accident.
- `product-plugin`: the download failure contract stops requiring signal wording that Windows cannot produce, and the identity configuration path it names gains the Windows default.
- `control-link`: the host's board-port line settings become a stated contract, with DTR asserted as part of opening the port on every platform rather than left to a platform default.

## Impact

- `crates/daemon`: `endpoint.rs` (transport-neutral endpoint, per-platform claim/bind/clear, uid checks Unix-only), `server.rs` (accept loop over the transport seam), `log.rs` (`prepare_private_dir` per platform, state path fallback), `identity.rs` (configuration path fallback), `paths.rs` (new: the one place a Windows default is resolved), `repl.rs` (the REPL port is opened with DTR requested), `lib.rs` (exports), `Cargo.toml` (`libc` becomes a Unix-only dependency).
- `crates/hand`: `client.rs` (connect, probe, timeouts and attachment streams over the seam), `spawn.rs` (per-platform detachment, with the Windows `CreateProcessW` transaction and its single `unsafe` module), `cli.rs` (`/tmp`-specific hints, `XDG_RUNTIME_DIR` guidance), `attach.rs` (raw mode and signal handling Unix-only), `download.rs` (exit-status wording), `Cargo.toml` (`nix`/`signal-hook` become Unix-only dependencies, `windows-sys` a Windows-only one).
- `crates/control-link`: `serial.rs` asserts DTR as part of opening the control port, keeping the line settings, the budget and the refusal message unchanged.
- Workspace `Cargo.toml`: `unsafe_code` moves from `forbid` to `deny`, with one audited Windows-only `#[allow(unsafe_code)]` (the detached spawn cannot be built safely on stable), and `tokio` gains `rt-multi-thread`.
- Tests: the existing Unix integration tests stay as they are and are gated to Unix; a Windows suite covers endpoint claiming, detached start, path resolution and transport classification, so `cargo test` is meaningful on both hosts.
- `doc/design.md`: the endpoint row (the pipe name is derived from the state directory, not the fixed `\\.\pipe\hand-daemon`), the platform-facts table, the attach scope note, the board-port row that states DTR, and the three statements this change makes platform-specific - the lock/unlink narration and the spawn row (`§1.1`) and the programmer's "died of a signal" wording (`§3`).
- Not affected: the JSON-RPC wire format, method names, error kinds, `hand-contracts`, the control-link frame format, payload encoding, canonical vectors and exchange budget, board firmware, and the serial/COM locator rule (attribution already never uses port names).
