# Design

## Context

See proposal.md - Why. The current model has two concepts where one suffices:

- Identity is the state directory, resolved as `XDG_STATE_HOME` → `HOME/.local/state`
  → `%LOCALAPPDATA%`; the lock and the log live there, and the
  Windows pipe name is a digest of it.
- The Unix endpoint is a second location, `${XDG_RUNTIME_DIR:-/tmp}/hand-<euid>/daemon.sock`,
  guarded by an effective-uid probe, directory ownership and symlink checks and a
  derived `sun_path` limit, and bridged back to the identity by a `daemon.endpoint`
  record and the "daemon answers elsewhere" error.

Three facts of an agent's sandboxed shell (Claude Code's Bash tool, built on
bubblewrap on Linux and Seatbelt on macOS; unsandboxed on native Windows) shape the
approach. On Linux the whole host tree is bound read-only, so a lock or socket under
`$HOME` is visible from inside and `flock` still excludes across mount namespaces;
Unix sockets are blocked by default (`socket()` fails `EPERM`); every call is its own
PID namespace, so a daemon started inside dies with the call. On native Windows there
is no sandbox, but Git Bash sets `HOME` and PowerShell does not, which today names
two state directories and two pipes for one user.

The CLI test harness fakes `XDG_STATE_HOME`, `XDG_RUNTIME_DIR` and `HOME` per test
and runs tests in parallel, so it relies on the redirectability this change removes.

## Goals / Non-Goals

**Goals:**

- One concept on every host: the user's state directory is the identity and names
  the lock, the log and the endpoint.
- A sandboxed or otherwise foreign command never spawns a daemon beside a running
  one; it reaches it or fails with a hint that names the actual obstacle.
- Windows and Unix differ only in transport (socket file or pipe name) and
  permission model (mode bits or ACL).
- The harness proves the single-slot guarantee by using it.

**Non-Goals:**

- Detecting a sandbox from inside a process; no cross-platform signal exists.
- Exclusive serial-port opens as defence in depth against two daemons on two OS
  users or two machines.
- Keeping `XDG_STATE_HOME` or `XDG_RUNTIME_DIR` working in any reduced role.
- Changing where device configuration (`XDG_CONFIG_HOME`) lives.

## Decisions

**D1. The state directory is one fixed location per OS user and nothing redirects
it.** `state_dir()` becomes `$HOME/.local/state/hand` on Unix and `%LOCALAPPDATA%\hand`
on Windows, answered by each platform's `sys` module; `log.rs` keeps no chain.
`XDG_STATE_HOME` is dropped rather than kept for the log alone: a "state" variable
that redirects the log but not the lock gives the log and the lock two roots and the
spec an extra sentence for nothing. *Alternatives:* anchoring on the uid under `/tmp`
(no `HOME` needed, but subject to tmp cleaners deleting a held lock file and a
pre-created leaf as a denial-of-service vector); per-machine (needs a system location
and ACL work for a benefit - two users sharing a board - the product does not ask for).

**D2. The endpoint lives in the state directory.** On Unix the socket is
`<state dir>/daemon.sock`; the uid probe, the ownership and symlink checks, the
`/tmp` fallback, the `daemon.endpoint` record, `recorded_socket` and the elsewhere
error and hints are deleted. *Alternative:* keeping the `XDG_RUNTIME_DIR` socket and
the record (rejected - it keeps the whole second concept alive to reach the host
daemon under one sandbox setting that replaces `$HOME` with a private tmpfs, itself
an open defect of that sandbox). Abstract sockets were not considered: Linux only.

**D3. Windows does not consult `HOME`.** Git for Windows' wrapper sets it; PowerShell
and CMD do not; Claude Code's `env` block can set it per project. The OS-assigned
per-user directory on Windows is `%LOCALAPPDATA%`, so that is the anchor. The
`STATE_PATH_FAILURE` text names one variable per platform.

**D4. The lock is the arbiter before any spawn.** `ensure_running` opens the lock
read-only (no create, so `status` keeps creating nothing) and tries a non-blocking
exclusive lock. Held: no spawn; keep probing the endpoint within the existing
startup budget and report the holder, or fail naming the lock and the log. Free:
spawn as today. The settle window after a spawned child's exit stays for the one
race that remains - two starts that both found the lock free. *Alternative:*
replace-on-start (rejected: a daemon started from a sandboxed shell is doomed and
would leave the host without one). *Note:* `flock` and `LockFileEx` both work on a
read-only handle, so the probe works under a read-only bind.

**D5. A claim never removes a live endpoint.** `claim` takes the lock, then connects
to the socket path: a connection means a daemon (or a stand-in) owns it, so the
newcomer releases the lock and answers already-running; a refused connection or a
missing path is cleared and bound. On Windows the first-instance flag already
refuses a taken name, so nothing changes there.

**D6. The kernel judges the socket path length.** `bind` failing with the
platform's name-too-long error is mapped to one `ipc-unavailable` message naming the
path and the state directory. `SUN_PATH_MAX`, its derivation, the `path_limit`
suite and the daemon crate's `libc` dependency are deleted. *Alternative:* keep the
derivation and the measured-length message (rejected: one more invariant to keep in
sync for a number the kernel already has).

**D7. Connect failures are classified by cause.** `socket()` failing `EPERM` means
the environment forbids Unix sockets (seccomp or Seatbelt); `connect()` failing
`EACCES` means another user owns the endpoint. Each gets its own hint - reach the
daemon from outside this environment; the daemon was started by another user -
instead of today's "inspect the endpoint and the daemon log".

**D8. The socket is created `0600`.** With the ownership check gone, this is what
keeps a daemon an elevated shell started in another user's `HOME` unreachable for
that user: the connect is denied and D7's hint names the cause. A lock file such a
shell leaves behind is reported by the existing lock-open failure.

**D9. The harness uses the real slot.** `Sandbox` keeps a scratch root for the
working directory, `XDG_CONFIG_HOME` and diagnostics, and inherits `HOME` and
`LOCALAPPDATA`. A process-wide mutex in `hand/tests/common` serializes every test
that binds the endpoint, starts a daemon or runs a stand-in; taking the slot stops
whatever daemon answers first; teardown checks the real lock is free. The per-test
`runtime`, `state` and `home` directories, the `cfg` arms that located the endpoint
per platform, `command_with_daemon`, `command_with_runtime` and `is_root` are
deleted. The daemon crate's own `claim_with`/`in_dir` tests keep explicit scratch
paths and the `scratch::root` length check, because they bind under a scratch root.

**D10. The Purpose edit happens in the main spec at apply time.** A delta cannot
carry a Purpose, so the `daemon-lifecycle` Purpose is edited in `openspec/specs` as
the first apply step, before any code moves, and archived as usual. `ipc-protocol`'s
Purpose names no location and stays.

## Risks / Trade-offs

- [A sandbox that replaces `$HOME` with a private tmpfs hides the whole directory;
  the sandboxed command starts a call-private daemon without the board instead of
  reaching the host's.] → Accepted. The host keeps exactly one daemon; the setting
  is an open defect of that sandbox (writes into `$HOME` are silently lost); the
  alternative keeps the second concept alive for this one case.
- [Serializing endpoint-owning tests lengthens the suite's wall-clock time.] → Only
  tests that own the slot take the mutex; the first run measures the cost.
- [Running the suite stops the developer's daemon and appends to the real
  `daemon.log`.] → Accepted by the product owner; the next command restarts the
  daemon lazily; `doc/testing.md` says so.
- [An elevated shell keeping another user's `HOME` starts a daemon in that user's
  directory.] → D8 keeps it unreachable for that user; the lock file it may leave
  is refused with the existing lock-open error. The previous uid check refused the
  elevated shell itself; this is the one protection traded for simplicity.
- [The Windows detached spawn falls back into the caller's job when breakaway is
  denied.] → Unchanged by this change. Whether an agent launcher's job object ends
  a lazily started daemon with the session is a native Windows observation kept as
  a workflow follow-up, not a design change.
- [Old daemons and the `/tmp/hand-<uid>` directory of a previous build.] → No shim.
  The migration says to stop the old daemon first; the directory is inert.

## Migration Plan

1. Stop a daemon started by the previous build (with that build) before upgrading;
   the new build does not look at `/run/user/*/hand-*/` or `/tmp/hand-*/`.
2. Unset `XDG_STATE_HOME` and `XDG_RUNTIME_DIR` for `hand` where they were set;
   they are no longer read. `/tmp/hand-<uid>/` can be removed.
3. On Windows, a daemon previously started from Git Bash lived under
   `%USERPROFILE%\.local\state\hand`; it is stopped in step 1 and its directory is
   inert.

Rollback is a rebuild of the previous version; it finds its own locations again as
long as the directories still exist.
