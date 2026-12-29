# Design

## Context

See `proposal.md` - Why. The constraints that shape this design:

- **Two I/O styles already exist.** `crates/hand/src/client.rs` is entirely blocking `std::os::unix::net::UnixStream` (`probe`, `call_socket`, `attach`, `LeaseSession`, `wait_until_gone`), while `crates/daemon/src/server.rs` is tokio (`UnixListener`, `UnixStream::into_split`, `OwnedReadHalf`/`OwnedWriteHalf`). The daemon runs on a `new_current_thread` runtime (`crates/hand/src/cli.rs`), so the daemon side must work on a single-threaded runtime.
- **Lints, and the one place they moved.** `warnings = "deny"` and `clippy::all = "deny"` stay workspace-wide. `unsafe_code` moves from `forbid` to `deny` because the Windows detached spawn cannot be expressed with `std` (D7); exactly one Windows-only module carries `#[allow(unsafe_code)]` and a `SAFETY:` note per call. Every `cfg`-gated import is gated with its user.
- **Timeouts are load-bearing.** `probe` budgets the readiness wait (10 ms polls, 250 ms attempts, 15 s total), `call_socket` applies `IO_TIMEOUT`, `LeaseSession` bounds each exchange, and `wait_until_gone` bounds the stop wait. A blocked read with no timeout would hang `daemon start` and `attach` forever.
- **The endpoint is recorded.** `log::recorded_socket()` reads `<state dir>/daemon.endpoint`, the one-line record a daemon writes beside its lock, and `cli::answering_elsewhere` probes it. The lock itself is `std::fs::File::try_lock`, which is already portable; the record is a separate file because Windows refuses reads of a range a lock holds (D12).
- **`serialport` 4.10.1 works on both hosts.** On Windows it derives `interface` from the composite HWID (`MI_xx`, hex) and `location` from `SPDRP_LOCATION_PATHS`, and it prefixes `\\.\` itself, so `COM7`-style names from enumeration open as reported. `doc/design.md`'s rule that port names never determine locators therefore already holds on Windows.

## Goals / Non-Goals

**Goals:**

- One transport seam that both the blocking client and the async daemon implement, so no command, module or test has to know which platform it is on.
- Endpoint, path and spawn behaviour that is *specified per platform* rather than a Unix rule bent by `cfg`.
- A test suite that is meaningful on Windows without rewriting the Unix harness.

**Non-Goals:**

- Raw Windows console mode, console control-event handling, and true half-close parity for `channel attach` (deferred; the Windows behaviour is specified and documented instead).
- Making the Unix client async, adding protocol versions, changing any JSON shape, or replacing `tokio`.
- Windows service integration (SCM), MSI packaging, and CI workflow files - none of these exist for Unix either.

## Decisions

### D1. One seam, two halves: a blocking client transport and an async daemon listener

`hand-daemon` gains a transport module that owns the platform split:

- `Endpoint` keeps its public shape (`dir()`, `socket_path()`, `base()`, `display()`, `check_directories()`, `ensure_dir()`) but stops assuming a filesystem path: on Windows `socket_path()` returns the pipe path `\\.\pipe\hand-<name>` as a `PathBuf`, so `client.rs` and `recorded_socket()` keep their shape.
- `EndpointGuard` yields a `Listener` (Unix: `UnixListener` from the bound socket; Windows: a pipe listener) instead of a `UnixListener`, and hands out `&mut Listener` so the serve loop can accept without owning it.
- `claim`/`remove_socket` become platform-aware: Unix keeps unlink-then-bind and the stale-file rule; Windows binds the first pipe instance and has nothing to remove.

`server.rs` then stops naming `UnixListener`/`UnixStream`: it accepts `Listener::accept() -> Connection`, and the loop keeps each accepted `Connection` whole, borrowing it for the read and for the write instead of splitting it. On a pipe a split half cannot be disconnected, and a cancelled read on one has the failure mode D14 records.

*Alternatives considered:* gating whole modules with `#[cfg(unix)]` and duplicating the serve loop on Windows (two copies of 2000 lines of dispatch to keep in step); wrapping the transport in a socket2-based abstraction (socket2 does not do named pipes).

### D2. The Windows endpoint is derived from the daemon state directory

The pipe name is `\\.\pipe\hand-<32 hex>` where the hex is a 128-bit FNV-1a-style digest of the state directory's normalized path, computed with two different offset bases over a lower-cased rendering (Windows paths compare case-insensitively). Rationale:

- The state directory *is* the daemon identity, so deriving the endpoint from it makes "one daemon per state directory" true by construction and keeps two state directories on two endpoints.
- `XDG_RUNTIME_DIR` must not name a second endpoint on Windows, because there is no per-user runtime directory to give it meaning; ignoring it there is the only reading consistent with the daemon-lifecycle spec.
- The name is a fixed length, so the pipe-name limit can never be hit from user input; the limit check stays as a guard on the derivation, and the spec's over-long-endpoint scenario stays a Unix fact.
- The recorded endpoint lives in `<state dir>/daemon.endpoint`, not in the lock file: Windows refuses reads of a range held by `LockFileEx` (measured `ERROR_LOCK_VIOLATION`), so a record inside the lock is unreadable exactly while a daemon runs, which would leave `answering_elsewhere` - this decision's safety net - dead on Windows (D12).
- The endpoint is recorded as a `PathBuf`-holding line in its own file, `<state dir>/daemon.endpoint` (D12), so `answering_elsewhere` keeps working as the safety net for a casing or spelling difference that produced a second name.

*Alternative considered:* the fixed `\\.\pipe\hand-daemon` in the current `doc/design.md` - rejected because it makes two state directories collide, contradicting the daemon-lifecycle spec.

### D3. Windows client connections are a blocking facade over one process-wide tokio runtime

`client.rs` needs `Read + Write`, `set_read_timeout`, `set_write_timeout`, `try_clone`, `shutdown(Write)` and a connect that fails fast. On Windows the connection type is:

- a single lazily built, process-wide **multi-thread** runtime (2 worker threads) held in a `OnceLock`, entered per operation with `Runtime::block_on` - timers are armed *inside* the async block, because one created outside a runtime has no reactor;
- a `NamedPipeClient` used through its own readiness API (`readable`/`try_read`, `writable`/`try_write` behind a `tokio::sync::Mutex`) rather than `tokio::io::split`: a split client half cannot reach `NamedPipeClient::disconnect`, and D3's `shutdown(Write)` has to end a pending read;
- every read and write wrapped in `timeout(read_timeout, ...)`/`timeout(write_timeout, ...)`, so the existing budgets become real timeouts instead of hangs;
- `try_clone()` sharing the write half and refusing to be a second reader;
- `shutdown(Write)` marking the connection self-closed and waking a pending read, which then reports end-of-file, and pipe-closed errors (`ERROR_BROKEN_PIPE`, `ERROR_PIPE_NOT_CONNECTED`) mapped to EOF for parity with a socket. That is what makes `attach`'s end-of-input path a clean `0` instead of an `ipc-unavailable` error, and it is the only way an attachment ends from the client side on Windows, since no escape sequence is reserved there.

*Alternatives considered:* opening the pipe as a `std::fs::File` (no read timeout at all - readiness polling, lease exchanges and `wait_until_gone` would all become unbounded); making the whole CLI async (touches every command, `attach`'s stdin thread and the readiness loop, and risks Unix behaviour); a third-party pipe crate (new dependency with unproven timeout semantics); direct `windows-sys` calls for overlapped I/O (the workspace's single `unsafe` module is the detached spawn, D7a, and the transport is not where a second one belongs).

### D4. The Windows daemon listener always keeps one instance armed

`ServerOptions::new().pipe_mode(PipeMode::Byte).reject_remote_clients(true).first_pipe_instance(true)` creates the first instance at claim time; the instance is created and kept armed *before* the loop awaits a connect, and a cancelled `connect()` returns the same armed instance back rather than consuming it (D14). Consequences:

- concurrent clients (attach connections, lease sessions, probes) are served without a client ever seeing `ERROR_PIPE_BUSY` in the steady state;
- byte mode keeps the newline-delimited JSON stream byte-identical to the Unix socket;
- `first_pipe_instance` makes a duplicate binder fail loudly instead of interleaving two daemons, which complements the lock rather than replacing it;
- the client's `ERROR_PIPE_BUSY` path is still specified (bounded wait, then `ipc-unavailable`) for the moment the pool is momentarily short.

### D5. Paths: XDG first, Windows defaults second

Both `log::state_dir()` and `identity::directory()` keep the existing order (`XDG_STATE_HOME`/`XDG_CONFIG_HOME`, then `HOME`-derived), and only when neither names a location does Windows fall back to `%LOCALAPPDATA%\hand` (log, lock) and `%APPDATA%\hand\devices` (DUT files). The unresolvable-location errors name the variables of the platform that failed (on Windows: the `%LOCALAPPDATA%` / `%APPDATA%` alternative), because a hint naming only `HOME` is useless there. Resolution stays a pure function of an environment snapshot so precedence is unit-testable on both hosts.

*Alternative considered:* native-only Windows paths with no XDG support - rejected because `XDG_*` is an explicit isolation switch the tests and `doc/design.md` rely on, and the specs already treat it as authoritative.

### D6. Directory privacy is per platform

Unix keeps `0700` creation, the mode tightening, the symlink refusal and the effective-uid ownership checks (uid, `/proc`, probe file, ownership of base and leaf). On Windows `prepare_private_dir` creates the directory and relies on the per-user ACL inherited from `%LOCALAPPDATA%`/`%APPDATA%`; the ownership check does not exist, and the "exists but is not a directory" refusal stays portable. The named pipe's default security descriptor (creator + admins) supplies the endpoint isolation. A tighter directory ACL would need ACL APIs, which this change does not take on - the one `unsafe` module is the detached spawn (D7a).

### D7. Detachment is expressed once per platform, and Windows owns its process creation

Unix keeps `process_group(0)`, `Stdio::null()` for stdin/stdout and stderr appended to the log.

Windows cannot use `std::process::Command` for this. std spawns with `bInheritHandles = TRUE` and
offers no way to say otherwise on stable, so the detached daemon inherits every inheritable handle of
the caller - including the write end of a captured stdout. Measured on this host: with the caller
reading the CLI's stdout to EOF, the current shape holds the pipe for the daemon's whole life (6.02 s
of a 6 s child), a `cmd /c start` relay does the same (6.06 s), and only a process created outside
the caller's handle table closes it (WMI: 0.53 s). None of `Stdio::null()`, `DETACHED_PROCESS` or
`CREATE_NEW_PROCESS_GROUP` is the fix, and `CommandExt::inherit_handles` /
`spawn_with_attributes` are nightly-only in the installed toolchain.

So the Windows spawn is the reference implementation from `herdr-core` 0.1.21
(`crates/herdr-core/src/platform/windows.rs:540-619`), which solves exactly this for the same shape
of child (NUL stdin/stdout, stderr to a log file, no console):

- open `NUL` read/write and the log append-only, then `SetHandleInformation` **only** those two to
  inheritable, because std-opened files are not;
- one-element `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` over `[NUL, log]` via
  `InitializeProcThreadAttributeList` + `UpdateProcThreadAttribute`, with `STARTUPINFOEXW`
  (`STARTF_USESTDHANDLES`, `hStdInput = hStdOutput = NUL`, `hStdError = log`);
- `CreateProcessW` with `bInheritHandles = TRUE` (required by the attribute),
  `EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | DETACHED_PROCESS`, trying
  `CREATE_BREAKAWAY_FROM_JOB` first and retrying without it on `ERROR_ACCESS_DENIED`;
- the contract from `doc/design.md` that a daemon has no console stays, but
  `CREATE_NEW_PROCESS_GROUP` is dropped: it disables Ctrl+C for everything the daemon later starts,
  and `DETACHED_PROCESS` is what keeps the starter's console from reaching it.

Consequences accepted deliberately: the command line and environment block are rendered locally (a
quotter is now our code, tested with paths containing spaces and quotes), `windows-sys` becomes a
Windows-only dependency, the process and thread handles are kept so `Spawned::terminate` still kills
and reaps exactly the child it started, and the one module doing this is the only `unsafe` in the
workspace.

*Alternatives considered:* keeping std and documenting the leak (a sibling product, `herdr` 0.9.3,
ships that way; it wedges `Command::output()`, `$(hand daemon start)`, `assert_cmd` and CI capture
for the daemon's lifetime - the exact symptom that started this); a crate owning the transaction
(`running-process` 4.10.21, `windows-spawn` 0.1.0 - unaudited and unproven for this shape); WMI
(`wmi` 0.18.4, which `herdr` 0.9.3 falls back to - proven, but the daemon would have to open its own
log and `terminate` would lose its pid); waiting for stable
`CommandExt::inherit_handles` (no action available now).

### D7a. The workspace lint moves from `forbid` to `deny`, once

`unsafe_code = "forbid"` cannot be satisfied by any stable-safe implementation of D7. The workspace
lint becomes `deny`, and the Windows spawn module is the single item carrying
`#[allow(unsafe_code)]`, with a `SAFETY:` comment stating the invariants at every call: handles are
valid and owned until the call returns, the attribute list outlives `CreateProcessW`, and the
`STARTUPINFOEXW` pointer matches its declared `cb`. Every other crate and module keeps the deny in
effect, so a new `unsafe` outside that file fails the build.

### D8. Terminal and signal behaviour stay Unix-only, behind one inert Windows type

`attach.rs` keeps a single control flow. `RawTerminal` becomes a `cfg`-split type: on Unix the termios/signal implementation (entering raw mode, restoring it, `128 + signal` exits); on Windows an inert type whose `begin()` always reports "not a terminal" and whose `restore()` is a no-op. `escaping` is therefore false on Windows, which is the behaviour the channel delta specifies - stdin byte-exact, no prefix - and not a side effect to be worked around. `download.rs`'s `status.signal()` wording moves behind `cfg(unix)`; Windows reports the exit code it has and never mentions a signal.

### D9. Dependencies are gated, not added - except the one Windows FFI surface

`libc` moves to `[target.'cfg(unix)'.dependencies]` in `hand-daemon`; `nix` and `signal-hook` move to
`[target.'cfg(unix)'.dependencies]` in `hand`, and `nix` also leaves `hand`'s dev-dependencies for the
Unix-only dev table. `tokio`'s `net` feature (already enabled) provides
`tokio::net::windows::named_pipe`, and its `windows-sys` dependency is already in `Cargo.lock`. D7
adds one dependency for the Windows target only: `windows-sys` with the process, threading, handle and
security features the spawn needs. `tokio` also gains `rt-multi-thread` for D3's process-wide runtime;
no crate is added to the tree except `windows-sys`, which `tokio` already pulls in.

### D10. Tests: gate the Unix suite, add a Windows suite, keep resolution pure

- Integration tests that require Unix sockets, a pty, `nix`, `/tmp` or mode bits get `#![cfg(unix)]` at the top of the file; unit-test modules that assert Unix-only behaviour (uid refusals, `sun_path` limits, termios, `signal_hook`) get `#[cfg(unix)]`. The Unix harness is not rewritten.
- A Windows suite covers what only Windows can show: pipe-name derivation is deterministic and distinct per state directory, a second claim reports already-running, `daemon start` leaves a daemon that answers after the spawning process exits, `status`/`stop` round-trip, an absent pipe reads as "no daemon", and a busy pool reads as `ipc-unavailable`.
- Environment-snapshot seams (`state_dir`, `identity::directory`, endpoint derivation) get cross-platform tests with injected variables, so the precedence rules are proven on both hosts rather than only where the variables exist.
- The attach escape machine is already a pure function and stays tested on both hosts.

### D11. `doc/design.md` is corrected as part of this change

The endpoint row changes from the fixed `\\.\pipe\hand-daemon` to the state-directory-derived name, the platform-facts table gains the pipe dependency, the "Attaching to a channel" section records the Windows scope this change delivers and what the follow-up change adds, `§1.1`'s lock narration stops describing unlink-and-rebind as unconditional (it is the Unix rule; a pipe leaves nothing behind), `§1.1`'s spawn row stops naming `CREATE_NEW_PROCESS_GROUP` and states the handle-list rule from D7, and `§3`'s "died of a signal" phrasing becomes the Unix half of that failure. The README's attach section gets the same note.

### D12. The endpoint record is its own file, because the lock refuses reads

`<state dir>/daemon.endpoint` holds one line - the endpoint the daemon owns - written once the lock
is held and read by `recorded_socket()`. The lock file then holds only the lock.

Why: on Unix a `flock` is advisory and a record inside the lock file can be read; on Windows
`std::fs::File::try_lock` takes `LockFileEx` over the whole file and the platform refuses reads of a
locked range (`ERROR_LOCK_VIOLATION`, measured). With the record in the lock file, `recorded_socket()`
therefore returned `None` exactly while a daemon was running, so D2's safety net
(`answering_elsewhere`: "a daemon answers at X, this shell resolved Y") could never fire on Windows,
and the mismatch surfaced as a startup timeout instead of the intended message.

The change is spec-compatible as written: daemon-lifecycle already allows a daemon to keep "the log,
its endpoint and its lock file", and on Unix the socket path *is* the endpoint. No mixed-version
compatibility is owed - the CLI and the daemon ship as one version - so there is no fallback to the
old location.

### D13. What is verified by inspection, and why

Three Windows facts are asserted by reading code rather than by a test, and are recorded here so no
reviewer mistakes them for coverage: the pipe's default security descriptor is whatever
`CreateNamedPipeW` receives because no descriptor is passed (D6); a console interrupt is not channel
data because no console-control-event handler is installed (D8); and a denied connect maps to
`ipc-unavailable` because the classifier says so - producing a denied pipe needs another user or a
restrictive descriptor the endpoint never sets.

### D14. The serve loop's read must be cancel-safe on a pipe

`handle_connection` reads the next request while a dispatch may still be running, so the read is
cancelled whenever the dispatch completes first. On a Unix socket that cancellation is harmless; on a
Windows named pipe an overlapped `ReadFile` that is cancelled mid-flight consumes no data and leaves
the next read reporting 0 bytes, which the loop reads as "the peer is gone". Measured before the fix:
`device list` 20/20, `channel ls` 17/20 and `daemon status` 0/20 requests closed without an answer, on
a daemon that logged no error and stayed healthy for the fast method.

So the loop waits on `readable()` (cancel-safe) and then drains with a non-blocking `try_read`, framing
lines from an owned buffer - the same shape the CLI client already uses for its own reads - and only a
real end-of-file ends the connection. This is also why D10's Windows suite had to grow: every Windows
test that drove the real daemon used the instant `daemon.status` dispatch, so no Windows test could
have seen the defect.

The same class of bug had a second home, found only after the read was fixed (`channel ls` still lost
17 of 30 answers): the Windows listener took its armed pipe instance out of the struct *before*
awaiting `connect()`, and the serve loop cancels a pending accept whenever a connection finishes, so a
cancellation could destroy an instance a client had already connected to. The instance now stays put
across the await, and the take-and-rearm pair after it never awaits. The rule this decision generalises:
in the serve loop, an await that a completed task can cancel must not own state whose loss is silent.

### D15. Both board ports are opened with DTR asserted

A board's USB stack serves a CDC channel only while the host holds DTR: with DTR low the channel is
"disconnected" and the firmware neither reads the request nor answers it. On Unix this costs nothing
because the terminal layer raises DTR on open; on Windows the serial configuration starts with DTR
disabled and raises it only when the host asks, so the host that merely names the baud rate reaches a
Linux board and never a Windows one.

Measured on the attached board, with a probe that speaks the real framing outside this repository, both
ports silent or answered purely by the DTR level:

| Port | DTR low | DTR high |
|---|---|---|
| Control (`COM15`, interface 2), `ping` frame | `control link I/O: 信号灯超时时间已到 (os error 121)` | the whole response frame, every member decoded |
| REPL (`COM14`, interface 0), a bare `\r\n` | zero bytes until the read budget expired | the banner and `>>> ` within the first read |

The two board ports are `control-link::serial::open` (control port) and `repl::SystemRepl::open` (REPL
port); both ask for DTR as part of the open and keep the line settings, the budgets and the refusal
messages they already had. `serialport` 4.10.1 exposes this as `dtr_on_open(true)`, which it applies on a
best-effort basis (a refused pin toggle is discarded), so the guarantee is "asked for and never cleared",
not "established" - and the same call is the Unix termios default, so Unix behaviour is unchanged rather
than newly chosen. The capture ports (`channel::serial`) are not board ports: they are the CH344 bridge's
UARTs, opened at each channel's configured settings, and this change leaves their DTR at the platform
default. This is why the silence looked like a board fault: nothing in the daemon log, no error on the
board, and the port opens fine.

## Risks / Trade-offs

- **A serial-platform default that Linux does not have.** `serialport` 4.10.1 initialises the Windows
  serial configuration with DTR disabled (`windows/dcb.rs`, `fDtrControl = DTR_CONTROL_DISABLE`) and only
  raises it when asked, while the Unix termios default raises DTR on open. A board whose USB stack treats
  an unasserted DTR as a disconnected channel therefore answers on Linux and stays silent on Windows, with
  no error on either side beyond a read timeout. Measured on the bench: the same `ping` frame times out
  (`os error 121`) with DTR low and is answered in full with DTR high, on the control port and on the REPL
  port alike (D15). → The port contract states DTR, both open sites assert it, and the hardware task
  re-runs the exchange after the fix rather than trusting the setting by inspection.

- **`unsafe` in one file.** The Windows spawn is the workspace's only `unsafe`, and a mistake there is memory-unsafe, not merely wrong. → One module, `#[allow(unsafe_code)]` scoped to it, a `SAFETY:` note per call, the invariants restated in D7a, and tests that exercise a real detached start, a failing start (`terminate`) and argv quoting.
- **Our own command line and environment rendering.** A quotter bug would corrupt argv or the log path. → Tests with arguments containing spaces, quotes and a trailing backslash, plus the real `daemon start --foreground` invocation the CLI already uses.
- **`CREATE_BREAKAWAY_FROM_JOB` can be refused.** An interactive or CI job may reject breakaway. → The documented retry without the flag, and a start that still answers rather than failing.
- **A cancelled read looks like a closed peer.** This is not hypothetical: it was measured on this host (D14) and it silently degraded every command that takes longer than an instant. → The cancel-safe read, a slow-dispatch test through the real serve loop, and the rule that only a genuine end-of-file ends a connection.
- **No half-close on named pipes.** When stdin ends, the client disconnects, so bytes the daemon queued after that point are not read; on Unix they are drained. → Specified explicitly for Windows (`channel-management`), reads after our own shutdown report EOF, and the follow-up console change can add an escape prefix and an explicit end-of-input notification without breaking this contract.
- **`interface` metadata may be absent for some Windows drivers.** Attribution then refuses as `channel-attribution-ambiguous` (an existing kind) rather than guessing. → Verification task against real CH344 hardware; no spec is bent to the driver.
- **Case-insensitive path spelling changes the derived pipe name.** → Lower-cased normalization narrows it, and `answering_elsewhere` (now genuinely useful on Windows) reports the mismatch instead of starting a second daemon.
- **`File::try_lock` on network shares.** → Same caveat `doc/design.md` already states for `flock`; local disk is the supported setup.
- **A runtime in the CLI on Windows.** → One process-wide multi-thread runtime, created lazily, connections are short-lived; the Unix client keeps today's zero-runtime path.
- **`cfg`-gated code and `warnings = "deny"`.** → Imports and helpers are gated with the same `cfg` as their users; `cargo clippy --all-targets` is part of the task list on both hosts, not an afterthought.
- **Gated Unix tests can hide Unix regressions from a Windows-only developer.** → Gating is per file with a comment naming the reason, and the tasks keep a Unix verification step, matching the current workflow.

## Migration Plan

- Ship the CLI and daemon from one build on both hosts, as today; the IPC protocol stays at version 1, so no wire compatibility work is needed.
- No persisted state changes format except the daemon's endpoint record, which moves from the lock file into `<state dir>/daemon.endpoint` (D12); DUT files, plugin documents and caches are untouched. Windows had no working installation, so the new default directories are an initial choice rather than a migration; Unix users see no path change apart from that record.
- Rollback is reverting the change: nothing written by the new build is unreadable by the old one, and stopping the daemon before downgrading is the existing rule.
- Verification per host: `cargo fmt --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, and `cargo doc --workspace --no-deps --document-private-items` on Windows and on Unix.

## Open Questions

- Whether the follow-up console change delivers raw console input with the escape prefix, and how it names end-of-input now that nothing is left implicit. Deferrable: this change already specifies and tests the Windows byte-exact behaviour, and nothing here forecloses either option.
- The minimum Windows version to claim. Deferrable: named pipes and the tokio APIs used are available on every supported release; the verification task records what the hardware and drivers were tested on.
