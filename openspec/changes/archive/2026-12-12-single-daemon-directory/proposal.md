# Proposal

## Why

The daemon holds the board, so two daemons on one machine is a defect; yet the
current identity is a directory any environment variable can redirect
(`XDG_STATE_HOME`, and on Windows `HOME`, which Git Bash sets and PowerShell does
not), and the endpoint is a second concept layered on top (`XDG_RUNTIME_DIR`, an
effective-uid directory under `/tmp`, a record file bridging the two). Inside an
agent's sandboxed shell - Claude Code's Bash tool was observed - a sandboxed `hand`
therefore legitimately starts "its own" daemon beside the host's, and the test
suite spawns one daemon per test in parallel.

## What Changes

- **BREAKING**: One daemon per OS user. Its state directory - `$HOME/.local/state/hand`
  on Unix, `%LOCALAPPDATA%\hand` on Windows - is the identity and names everything in
  it: the lock, the log and the endpoint. No environment variable
  redirects it: `XDG_STATE_HOME` is no longer read, `XDG_RUNTIME_DIR` is no longer
  read, and Windows no longer consults `HOME`.
- The Unix endpoint becomes `<state dir>/daemon.sock`, created `0600`; the Windows
  endpoint stays the pipe named from the state directory.
- A command that finds the lock held never spawns a daemon: it waits a bounded time
  for the holder to answer and otherwise fails naming the lock and the log.
- A claim never removes a live endpoint: the leftover socket is cleared only when
  nothing answers on it.
- A connect refused for permission is reported as such, with the one step that
  reaches a daemon started by another user or unblocks a sandbox that forbids
  Unix sockets.
- The path-length refusal lets the kernel judge: a socket path the platform
  refuses is reported naming the path, without a derived limit.
- The CLI test harness stops faking the daemon's location: all tests in a binary
  share the real per-user slot through one mutex, may stop a daemon already
  running there, and leave it stopped.
- Removed: effective-uid probing and the `/tmp/hand-<uid>` fallback, directory
  ownership and symlink checks, the `daemon.endpoint` record and the "daemon
  answers elsewhere" error, the `sun_path` derivation and the `libc` dependency of
  the daemon crate.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `daemon-lifecycle`: identity is the OS user's state directory, not a redirectable
  one; the lock is probed before any spawn; a live endpoint is never removed; the
  log location loses its `XDG_STATE_HOME` and Windows-`HOME` fallbacks; the
  "second state directory" and "answers elsewhere" scenarios are removed.
- `ipc-protocol`: the endpoint requirement drops the runtime directory, the uid
  ownership check and the `sun_path` limit; the socket is private to its user by
  mode; the connect-outcome requirement names a denied connect and a forbidden
  socket.
- `integration-test-runtime`: tests in one binary share the single daemon slot and
  serialize on it.

## Impact

- `host/crates/daemon/src/log.rs`, `endpoint.rs`, `sys/unix.rs`, `sys/windows.rs`,
  `lib.rs`: the state-directory chain collapses to one source per platform; the
  uid, ownership, record and path-limit machinery is deleted; `claim` probes before
  it clears.
- `host/crates/daemon/Cargo.toml`: `libc` leaves the daemon crate.
- `host/crates/hand/src/cli.rs`, `spawn.rs`, `client.rs`, `sys/unix.rs`,
  `sys/windows.rs`: `ensure_running` probes the lock before spawning; the elsewhere
  path and its hints go; the denied-connect and forbidden-socket hints arrive.
- `host/crates/hand/tests/common/mod.rs` and every suite that set `XDG_RUNTIME_DIR`,
  `XDG_STATE_HOME` or `HOME` per sandbox: one shared slot, one mutex, no per-test
  endpoint juggling.
- `host/crates/daemon/tests/path_limit.rs` is deleted; `openspec/specs` deltas for
  the three capabilities above; `doc/design.md` §1.1/§1.2 and the `libc` row of
  §1.3; `doc/testing.md` harness description.
- Accepted costs: a sandbox that replaces the home directory with a private tmpfs
  hides the whole directory, so a sandboxed command there starts a call-private
  daemon without the board instead of reaching the host's; the host still has
  exactly one. An elevated shell that keeps another user's `HOME` is no longer
  refused by a uid check; the `0600` socket keeps that daemon unreachable for the
  user instead. The path-too-long message no longer states the measured length.
- Out of scope: exclusive serial-port opens as defence in depth; detecting a
  sandbox from inside; the `XDG_CONFIG_HOME` device configuration; whether a
  Windows job object that forbids breakaway ends a lazily started daemon with the
  agent session (a native observation kept as a workflow follow-up).
