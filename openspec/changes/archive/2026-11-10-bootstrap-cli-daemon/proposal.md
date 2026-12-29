# Proposal

## Why

- The SDK exists only as decisions: `doc/design.md` fixes the process model, the IPC contract and the CLI conventions, but no code exists, so every later capability (channels, flashing, plugins) has no process, transport or output convention to conform to.
- The control link RPC is owned by `hand-fw` and is not yet specified there, so the first slice of work must be the part that depends on no board at all.

## What Changes

- A Cargo workspace appears: `crates/contracts` (shared types), `crates/daemon` (daemon runtime), `crates/hand` (the binary), with a `rust-version` floor on the host's default stable toolchain, and format/lint gates.
- `hand daemon start|status|stop` exist. `start` ensures a daemon is running (idempotent, detached, `--foreground` for debugging), `status` only observes and never creates one, `stop` ends it.
- Any later command that needs daemon-held state repeats what `start` does: probe the endpoint, spawn detached when nothing answers, wait for readiness.
- One daemon per daemon state directory — normally one per user — is decided by an exclusive lock on a lock file in that directory, not by a PID file: a newcomer that cannot take the lock reports the running daemon, and the lock dies with the process, so a crash leaves a stale socket the next daemon replaces.
- The IPC transport goes live: JSON-RPC 2.0, newline-delimited, UTF-8, over a Unix domain socket at `${XDG_RUNTIME_DIR:-/tmp}/hand-<effective UID>/daemon.sock`, with a hand-rolled dispatcher and two methods, `daemon.status` and `daemon.stop`. The Windows named pipe stays out of this change because nothing here can compile or exercise it.
- The CLI output contract is enforced for the first time: human-readable by default, a single JSON object with `--json`, `0`/non-zero exit status, an answered query exiting `0` even when the answer is negative, and structured `{kind, message, hint}` errors on stderr in both modes.
- A detached daemon's diagnostics land in `$XDG_STATE_HOME/hand/daemon.log` through stderr redirection at spawn time; a foreground daemon writes to stderr; neither keeps on-disk state besides the log, its endpoint and its lock file.

## Capabilities

### New Capabilities

- `daemon-lifecycle`: the daemon as a process — start on request, readiness, single instance per endpoint, stale endpoint recovery, detachment, stop, and where its diagnostics go.
- `ipc-protocol`: the client/daemon transport — endpoint locations, JSON-RPC 2.0 line framing, method namespacing, and the error payload a failure carries.
- `cli-conventions`: the contract every `hand` command obeys — human-readable default, `--json` object shape, exit status, and structured errors.

### Modified Capabilities

None — the project has no specs yet.

## Impact

- New code: three crates, no hardware access; nothing in this change opens a serial port or talks to a board.
- New dependencies: `clap`, `tokio` (features `rt`, `net`, `io-util`, `sync`, `macros`, `time`), `serde`, `serde_json`, `thiserror`; dev-only `assert_cmd`. Deliberately not declared directly, until a module needs them: `serialport-rs`, `regex`, `tabled`, `tracing`, `tempfile`, `predicates`. `assert_cmd` pulls `predicates` in transitively; that is accepted, nothing uses it directly.
- Docs: `doc/design.md` §1.1–§1.3 are updated to the exclusivity, detachment, log-destination, endpoint-path, namespace, error-payload and tokio-feature decisions this change implements.
- External: `hand-fw` is untouched; no RPC method beyond the daemon's own two is defined, so the board control link is not exercised.
