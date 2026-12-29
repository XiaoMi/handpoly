# Design

## Context

See `proposal.md` — Why. Two constraints shape everything below:

- `openspec/specs/` is empty and no code exists: this change creates both the workspace and the first specs.
- The board control link is not specified in `hand-fw` yet, so nothing in this change may depend on it. `doc/design.md` §1.1–1.3 already carries the process-model, endpoint, detachment and log-destination decisions this change implements.

## Goals / Non-Goals

**Goals:**

- A workspace that compiles and passes format/lint gates, with the three crates `doc/design.md` §1.4 names.
- A live daemon path: claim, serve, stop, recover from a stale endpoint — exercised end to end by integration tests on this host.
- The CLI conventions in force from the first command, so later capabilities inherit them instead of retrofitting them.

**Non-Goals:**

- No hardware access: no serial port, no control link, no channels, no flashing.
- No `--dut` / `--target` selection (FR-CC-5) — there is nothing to select yet.
- No CI pipeline and no cross-platform verification: the Windows named-pipe and spawn paths are out of scope for this change and return as a separate change once a Windows job exists.
- No table rendering, no log-rule matching, no plugin loading.

## Decisions

### D1 — Three crates, created empty

`crates/contracts` (IPC types, error kinds), `crates/daemon` (library, so integration tests can drive it), `crates/hand` (binary, thin client + `daemon` subcommands). Alternative rejected: one crate with three modules — the daemon must be a library for tests, and moving types out of a binary crate later means rewriting imports across every module.

### D2 — Dependency set introduced only where a module needs it

Runtime: `clap` (derive, `default-features = false`, features `std`, `help`, `usage`, `error-context`, `derive`), `tokio` `default-features = false` with `rt`, `net`, `io-util`, `sync`, `macros`, `time`, `serde` (derive), `serde_json`, `thiserror`, and `libc` — added by explicit human ruling to read the platform's own `sun_path` size instead of a hand-written table (D3). `libc` is already compiled into the binary through `tokio` → `mio`, so declaring it directly costs one dependency edge and one `const` expression, not new code. Dev-only: `assert_cmd`.

Rejected for this change: `fs4`/`fd-lock` (the endpoint is its own mutex, see D3), `tracing` + `tracing-subscriber` (the start, stop and connection events are written with `eprintln!`; the subscriber would pull the `regex` family in for nothing — logging is introduced when a module produces structured logs), `tempfile` and `predicates` (dev helpers whose jobs are a dozen lines each here; `assert_cmd` drags `predicates` in transitively, which is accepted but never used directly), and everything scheduled for later waves (`serialport-rs`, `regex`, `tabled`).

`tokio` runs `current_thread`: the daemon serves a handful of short connections and has no parallel work yet. `rt-multi-thread` enters when per-DUT queues exist.

`clap` with exactly those features compiles and prints `--version` from `#[command(version)]`; the `cargo` feature (crate metadata macros) is not needed.

### D3 — An exclusive lock on a lock file decides ownership

The daemon opens `<state dir>/daemon.lock` — `$XDG_STATE_HOME/hand/daemon.lock`, falling back to `$HOME/.local/state/hand/daemon.lock`, next to the log — created `0600` inside a `<state dir>` this build creates as `0700` (it holds the lock and the log, so it is tightened like the runtime directory), and takes an exclusive, non-blocking lock on it. It lives beside the log rather than beside the socket because it must be findable when the caller's `XDG_RUNTIME_DIR` differs from the daemon's; that is what makes the mismatch case below detectable at all. On Unix that is `flock(LOCK_EX | LOCK_NB)`, on Windows `LockFileEx` with `LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY`; `std::fs::File::try_lock` is exactly that, so no crate is involved and nothing is platform-specific in our code.

A lock that cannot be taken means this user already has a daemon, so the newcomer reports already-running and exits without touching any file.

Owning the lock *is* ownership, and that is what lets the winner act without further coordination: it truncates the lock file, writes the socket path it is about to use into it, then unconditionally removes whatever sits at that path and binds it. A second claimant cannot race the removal because it is blocked on the lock, not on the name. On exit the daemon unlinks the socket and the lock dies with the process: a crash leaves a stale socket file and a stale lock *file*, never a live claim, so the next start unlinks and binds again.

The recorded path is the lock file's second job. When a client cannot connect to the endpoint it resolved, it reads the recorded path and, if a daemon answers *there*, fails with `ipc-unavailable` naming both paths and telling the user which variable to change — instead of silently starting a second daemon for a different `XDG_RUNTIME_DIR`.

This replaces the hard-link publication, the private socket name with a nonce, the `(device, inode)` confirmation and the starter's pid reconciliation, all of which are deleted. The concurrent-claim race is not narrowed now but closed: a second claimant never gets past the lock, whether a CLI spawned it or it was started with `--foreground`.

Two checks run before the lock is taken, because they decide whether the directory may be used at all. When `XDG_RUNTIME_DIR` is explicitly provided, its owner must be this process's effective user, and the leaf `hand-<euid>` directory must always be owned by it: a directory owned by someone else is refused as `ipc-unavailable` naming the path and both user ids, which is what turns `sudo -E` — root's endpoint inside the invoking user's `$XDG_RUNTIME_DIR` — into an explicit refusal rather than a root daemon behind a socket the user can reach. The check uses `symlink_metadata` and one shared pure function, called by both the spawning CLI and the daemon, so a symlink at the leaf is refused rather than followed. The `/tmp` fallback is exempt from the base check because `/tmp` is root-owned by design; there the leaf directory carries the isolation. And the whole socket path must fit the platform's `sun_path`, whose usable length this build derives from the platform's own definition rather than hard-coding a table: `core::mem::size_of::<libc::sockaddr_un>() - core::mem::offset_of!(libc::sockaddr_un, sun_path) - 1` as a `const` — one expression, no `cfg` arms, no `unsafe` (so `unsafe_code = "forbid"` stands; the reference implementation reaches the same number through `zeroed()`), exact on every Unix. It cannot silently reject a path the kernel would accept: a hand-written `91` for "other Unix" would have refused valid 92–103 byte paths on the BSDs. An overlong path is refused as `ipc-unavailable` naming the measured length, the limit and a way out.

The hint is executable, not descriptive: it names the base directory that re-resolves to the recorded socket, and when that daemon sits under `/tmp` it says to unset `XDG_RUNTIME_DIR`, because setting it to `/tmp` is refused by the ownership check. A lock file that is missing, empty or records a path that no longer answers is not an error: the command takes the ordinary not-running path.

The lock file itself must survive: if something removes it while a daemon runs, a later claimant creates a new inode, locks it and clears the live daemon's socket. Nothing in the daemon unlinks it, and that is a property to keep.

Assumption worth stating: `flock` and `LockFileEx` are only meaningful on local filesystems. On NFS or another network mount the lock may be advisory across clients or unavailable, and two hosts could both believe they own the endpoint. The endpoint lives on a local tmpfs or the local disk in every supported setup; if `XDG_RUNTIME_DIR` points elsewhere, the guarantee degrades to whatever the mount offers, which is why the ownership and length checks do not depend on the lock.

One consequence is documented rather than prevented: two state directories using the `/tmp` fallback resolve the same leaf, so the second daemon's bind removes the first one's socket path and leaves it resident but unreachable until it is killed. Since the state directory is the identity, mixing state directories is a deliberate act; the removed fallback tests used to serialize on it instead of pretending it is free.

### D4 — Detachment without a platform crate

The spawning CLI uses `std::process::Command` with `process_group(0)`, `stdin`/`stdout` null and `stderr` redirected to the log file. `process_group(0)` leaves the daemon in its own process group, so a closing terminal's `SIGHUP` does not reach it. Alternative rejected: `libc::setsid()` — stronger, but a new direct dependency for a property nothing in this suite verifies any more (see D8).

The readiness wait after spawning is 15 s total, connecting every 10 ms with each attempt capped at 250 ms so a hung peer cannot overrun the budget; when it expires the command fails with `daemon-start-timeout` naming the endpoint and the log path, so the operator knows exactly what to read next. A spawned child that exits without answering is not a failure by itself: another start may have won the lock, so the CLI keeps probing for a 2 s settle window and reports the daemon that came up before it concludes the child failed. 15 s rather than 5 s because a busy machine or a just-restarted daemon can take seconds to answer, and a false timeout is worse than a slow start.

### D5 — Diagnostics are an appended log file

A detached daemon writes to `$XDG_STATE_HOME/hand/daemon.log` (fallback `$HOME/.local/state/hand/daemon.log`), opened in append mode and fed by the stderr redirected at spawn. A foreground daemon writes the same lines to stderr and touches no file. One line per event: `2026-11-09T08:12:31Z INFO daemon.started pid=1234 endpoint=/run/user/1000/hand-1000/daemon.sock`. No rotation, no subscriber stack, no other files besides the log and its endpoint.

### D6 — IPC is hand-rolled on `tokio::io`

One JSON-RPC object per line, read with `AsyncBufReadExt::read_line` and written with `write_all`; no codec crate. Requests are dispatched by matching the `namespace.method` string. This change implements exactly two methods: `daemon.status` (running, pid, `started_at`, endpoint, protocol version, connection count) and `daemon.stop` (answers first, then triggers shutdown through a `oneshot`). `connections` counts the client connections open at the moment the request is handled, this one included; `running` is always `true` in a daemon's own answer, and it exists so a CLI-side answer can share the shape.

Errors map 1:1 into `error.data = {kind, message, hint?}`. The vocabulary is the same on both sides — `error.data.kind` on the wire, stderr `kind` in the CLI — and it holds eight kinds. Protocol failures are pinned one to one to their JSON-RPC code: `parse-error` `-32700`, `invalid-request` `-32600` (also an unparsable `jsonrpc` field or a request that is not shaped like one), `unknown-method` `-32601`. Client-side kinds are `daemon-not-running`, `daemon-already-running`, `daemon-start-timeout`, `ipc-unavailable`, `internal`, where `internal` now means only a daemon fault. `protocol` stays `1`: the vocabulary is additive on the wire. A request without an `id` is a notification and SHALL NOT be answered; a byte stream that is not valid JSON is answered with `-32700` and must not kill the connection.

### D7 — CLI shape

```
hand daemon start [--foreground] [--json]
hand daemon status [--json]
hand daemon stop [--json]
```

`--json` is a subcommand flag, not a global one: exactly one spelling (`hand daemon status --json`) so there is one path to test.

| command | side effect | `--json` keys | exit |
|---|---|---|---|
| `start` | ensure a detached daemon, idempotent | same object as `status` | `0`, or `1` on timeout |
| `start --foreground` | run in the calling process until stopped | none — `--json` with `--foreground` is an argument error, because a foreground daemon reports through stderr | `0` when stopped, `1` when the endpoint is already claimed, `2` when combined with `--json` |
| `status` | none | `running`, `pid`, `started_at`, `endpoint`, `protocol`, `connections` — all six always present; the five other than `running` are `null` while not running | `0` when no daemon answers, including a published path with nothing behind it; `1` when it answers and the exchange fails (`ipc-unavailable`) |
| `stop` | end the daemon | `stopped`, `pid` | `0`, or `1` when nothing runs |

`started_at` is RFC 3339 in UTC (`2026-11-09T08:12:31Z`) so "later than" is comparable; `protocol` is the integer IPC version this build speaks (`1`). `stop` never starts anything. Exit status: `0` success, `1` execution failure, `2` argument error (clap's own). Errors are one JSON object on stderr in both modes; stdout stays empty on failure, so pipes stay safe.

### D8 — Test strategy: one representative test per requirement, not a wall

Integration tests drive the real binary with `assert_cmd`; each test gets its own `XDG_RUNTIME_DIR` and `XDG_STATE_HOME` under the system temp dir, keyed by process id and test name, so daemons cannot collide. `Sandbox::drop` stops what the test started and removes the directory; its `kill_live_daemons()` fallback reads `/proc`, so on a platform without `/proc` it finds nothing and is best-effort rather than a guarantee - recorded here rather than pretended. For the same reason the process-count assertion is Linux-only: the three tests that count live daemons guard that assertion with `cfg(target_os = "linux")`, and on any other platform the daemon's socket answer is the evidence.

The suite is deliberately smaller than the behaviour it covers: 53 compiled tests for the whole change. The rule is one representative test per requirement, chosen so that removing the mechanism makes it fail; a second test of the same mechanism is deleted rather than kept "for safety". The current set:

- CLI conventions: the three `daemon` subcommands listed under `Commands:` and resolving with `--json`, `--version`.
- Start: start from nothing, idempotence (same pid), a child that exits before answering reported as `daemon-start-timeout`, the detached log line plus the state/lock/runtime modes (`0700`/`0600`/`0700`).
- Concurrency: two simultaneous detached starts both succeeding with one daemon and the same pid; two simultaneous `--foreground` starts where exactly one wins and the loser reports `daemon-already-running`.
- Endpoint identity: absent/empty/stale lock files being an ordinary not-running answer, the recorded-endpoint mismatch naming both paths with an executable hint, and the ownership refusal outranking every other branch for `status` and `stop`.
- Lifecycle: `status` without a daemon exiting 0 without side effects, start-then-status, `stop` observable in the next status, a second `stop` reporting `daemon-not-running`, stale-endpoint recovery after `kill -9`.
- Foreground: serving until stopped with diagnostics on stderr, and a second foreground refused while one answers.
- Output: default text as one object, `--json`, and a failure as one JSON object on stderr with empty stdout.
- Socket length: an overlong `sun_path` refused with the measured length and the limit; the kernel accepting a path at the limit and refusing one byte over; the Linux literal `107` in `tests/path_limit.rs`.
- Daemon unit tests: path resolution under an explicit base and under the `/tmp` fallback, the leaf ownership refusal (both uids named), leaf-not-a-directory, symlink refusal, a fresh claim's private modes, lock loss (`AlreadyRunning`), an unresolvable state directory reported as `ipc-unavailable` naming the lock path and cause, the log sink's line format, the timestamp conversion.
- IPC: the kind literals, the kind-to-code pairing, the wire method names, the request round-trip, the success response shape pinned as a literal (`{"id":…,"jsonrpc":"2.0","result":…}`) because both ends otherwise share the struct, the error shape, the six `status` keys and the five nulls while not running; served: `status`, `-32601`, `-32700`, `-32600` from an unparsable `jsonrpc`, a notification never answered, two simultaneous connections, and a request pipelined behind `daemon.stop`.

Deliberately not tested, decided when the suite was cut in half. A regression in any of these is not caught here; that is the accepted cost of the smaller suite, and it is written down instead of implied:

- the 120-iteration double-start stress loop (the deterministic two-`--foreground` test covers the same interleaving);
- detachment across a closing pty (it tested the kernel and `script` rather than this build, and `Command` exposes no way to assert `process_group(0)`, so the property is visible in `spawn.rs` only);
- the `/tmp` fallback end to end (it needs the whole machine to have no other daemon for this user; the unit test keeps the path and the base-check exemption);
- the uid probe's file creation and unlink on this host (the probe stays in production for non-Linux, but its tests went with the two-cause seam, so on Linux it is compiled, not exercised);
- the remaining per-command duplicate refusals (the ownership precedence test covers `status` and `stop`; `start`'s refusal, the explicit-base-owned-by-another-user branch and the symlinked-leaf integration case are gone with them);
- `stop`'s failure when the endpoint keeps listening after its answer, and the readiness budget being paid in full by a silent endpoint;
- the start/stop `--json` payloads and text forms beyond the `status` pair, and the closed-stdout integration case (the already-closed-reader unit test keeps the broken-pipe behaviour);
- the top-level-array (batch) refusal, `stop`'s answer-before-shutdown ordering as its own test, and ids on two requests of one connection (the pipelined-behind-`stop` test covers the last two);
- the argument errors clap rejects by itself (`frobnicate`, unknown flag, `--foreground --json`);
- the `ProtocolKind` deserialization guard (the hand-written `Deserialize` was deleted with its only test);
- the serialization round-trips of `Request`, `Response` and `DaemonStatus` (the literal shape assertions replace them), `ErrorPayload`'s optional `hint` key in isolation, and the per-command `stop` result shape.

### D9 — Portable effective UID without a platform crate

Linux keeps the `/proc/self/status` fast path. Everywhere else the uid comes from a probe file: `create_new` under a random name in `std::env::temp_dir()`, read `metadata().uid()`, unlink it immediately. POSIX makes a newly created file's owner the effective uid, so this needs no crate and no subprocess. After the suite was cut in half the probe is production-only - the injectable seam and its unit tests are deleted, so on Linux the fallback is compiled but not exercised (see D8). When the uid cannot be learned the command fails as `ipc-unavailable` naming the endpoint path and the cause; it never falls back to a directory it cannot separate from other users.

## Open Questions

- **Endpoint fallback chain.** The reference implementation we compared against resolves `XDG_RUNTIME_DIR`, then `/run/user/<uid>` when it exists, then the state directory, and never puts the uid in the path. This change keeps `${XDG_RUNTIME_DIR:-/tmp}/hand-<euid>` for the reasons in `doc/design.md` §1.4 (one variable instead of three, byte-identical Linux behaviour, more `sun_path` headroom). If a later change has to support sandboxed macOS or a machine without a runtime directory, that chain is the candidate, and the uid-free path is its trade-off to re-decide.

## Risks / Trade-offs

- [Closing a terminal may still kill the daemon if `process_group(0)` is not enough somewhere] → the `daemon-lifecycle` "outlives its starter" scenario has no test after the trim (D8); the property rests on `process_group(0)` in `spawn.rs`, and if it turns out insufficient, `setsid` via `libc` replaces it.
- [`flock`/`LockFileEx` only mean something on a local filesystem] → the endpoint lives on local tmpfs or local disk in supported setups; the assumption is stated in D3 and the ownership/length checks do not depend on the lock.
- [The reference implementation we learned from does not verify directory ownership, so `sudo -E` is a hole there] → this change deliberately goes one step stricter than that reference; the ownership check is specified in `ipc-protocol`, unit-tested, and runs before every other branch of the commands the suite drives, which is the deviation we keep on purpose.
- [Two different state directories are two daemons] → accepted as design, matching the reference implementation: the state directory is the identity and `XDG_STATE_HOME` is a deliberate isolation switch. Duplication is only forbidden for endpoints resolved under one state directory, which the recorded-path diagnosis covers.
- [Windows support is deferred] → accepted and recorded in the proposal, design and spec scope; `doc/design.md` keeps it as the target, and the follow-up change lands it behind a Windows CI job rather than as code nothing compiles.
- [A daemon that holds the lock but never answers cannot be displaced] → accepted: the lock is the authority, so a wedged daemon makes the endpoint unavailable until it is killed; with no work to hang on yet, a liveness watch would be machinery without a user.
- [Hand-rolled dispatcher grows into a framework] → the method table is a flat match and stays flat; a JSON-RPC framework would still be a new dependency for two methods.
- [Integration tests spawn real daemons that survive a failing test] → every test's guard sends `daemon.stop` and the per-test runtime directory is removed afterwards, so a leak is bounded to one test directory.
