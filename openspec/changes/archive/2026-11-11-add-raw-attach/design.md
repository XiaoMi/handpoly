# Design: raw terminal input for `channel attach`

## D1 Scope

Raw mode, the escape prefix and signal restore exist only where the terminal has
`termios`: Unix. The workspace builds for Unix today and this change adds no
non-Unix branch: `nix` and `signal-hook` are ordinary dependencies, so no other
host is claimed to build. The spec says "Unix host" for exactly this reason.

One requirement changes: `channel-management` → `Full-duplex channel
attachments`. No command-line surface changes, so `cli-conventions` is
untouched. The daemon, the IPC contracts, channel state and leases are
unaffected: an attachment's input has always been an opaque binary stream.

## D2 Terminal mode

- The decision is made from stdin alone: `std::io::IsTerminal` on stdin, once,
  after the attach acknowledgement before replay starts.
- Raw means `cfmakeraw` on the stdin terminal's `termios` followed by
  `VMIN = 1`, `VTIME = 0`: no canonical buffering, no echo, no `ISIG`/`IEXTEN`,
  no input or output translation, one byte per read.
- The mode found at entry is kept verbatim and restored verbatim; no attempt is
  made to reconstruct or reset anything else about the terminal.
- The terminal is restored explicitly on the ordinary path — a failure there is
  `internal` rather than a clean exit — and a `Drop` guard restores it
  best-effort for the panic path, where no error can be reported.
- `nix::sys::termios` is the API: `tcgetattr`, `cfmakeraw`, `tcsetattr` with
  `SetArg::TCSANOW`. It is safe to call, so `unsafe_code = "forbid"` stays;
  §D6 fixes the version.

## D3 Escape machine

- Two states over the stdin byte stream: `Ground` and `Prefix`. The machine
  runs only in raw mode.
- In `Ground`, `0x01` is consumed and moves to `Prefix`; every other byte is
  emitted.
- In `Prefix`, `0x03` ends the attachment, `0x01` emits one `0x01`, and every
  other byte is emitted once. The prefix itself is never emitted.
- State lives across reads, so a prefix at the end of one read is resolved by the
  first byte of a later read. Emitted bytes within one read keep their order.
- The terminator ends the read it appears in: the bytes already emitted from that
  read are sent first, and any byte after it in the same read is discarded with
  the attachment, because the user typed it after the exit sequence.
- A read that emits nothing sends no `channel.input` notification, so a lone
  prefix neither delays nor reorders anything that follows it.
- Input that ends with a pending prefix — EOF, a failed write, the connection
  closing, or an error — drops that prefix: the user typed half an escape, not a
  byte.
- The machine is a pure function over `(state, byte)`, unit-tested without a
  terminal; the input thread only feeds it bytes and writes what it yields.

## D4 Where raw mode sits

- Order: attach acknowledgement → raw mode → input thread → replay and live
  output. Replay therefore lands on an unmangled terminal, and a key typed
  during replay is already escaped.
- The exit sequence stops the input loop and half-closes the socket exactly like
  end of file does today. The output pump then drains until the daemon closes,
  which is why the exit is clean and the process returns status 0.
- Escape handling is skipped entirely for non-terminal stdin, so a `0x01` in a
  script is data, `Ctrl-C` in a script is a byte, and EOF still ends the
  attachment.

## D5 Signals without `unsafe`

- `signal-hook`'s iterator is the safe API: it installs handlers and delivers
  signal numbers over a self-pipe, with no signal-handler work in our code.
- A thread is started for terminal stdin before the mode changes, so a signal in
  that interval still finds a restorer; a non-terminal attachment starts none.
  It owns a copy of the restored `termios`, waits for `SIGINT`, `SIGTERM`,
  `SIGHUP` or `SIGQUIT`, restores the terminal, and exits the process with
  `128 + the signal number`. The process exits normally at that number: with the
  handler installed, re-raising would only re-enter the handler, so
  death-by-signal is deliberately not claimed.
- The handler stays installed for the rest of the process; the CLI exits right
  after the attachment, so no other work observes it. Non-terminal stdin never
  installs a handler and keeps default signal behaviour.
- Handlers are installed before the terminal is put into raw mode, so no signal
  can kill the process in the interval where the terminal is already raw.
- A failure to install them leaves the default disposition in place and is not
  reported: the attachment is still correct, and the CLI exits right after it.
- A restore that fails in this path is not reported: the exit code carries the
  cause and the terminal was best-effort restored.
- When the attachment already failed, that failure is the reported cause and a
  failed restore does not replace it: the exit is not clean either way.

## D6 Dependencies

| Crate | Why | Surface used |
|---|---|---|
| `nix` (`term` feature) | safe `termios` and, in tests, `openpty` | `sys::termios`, `pty` |
| `signal-hook` | safe signal iteration, no `unsafe` in our crates | `iterator::Signals`, `consts::signal` |

The version is `nix 0.27`: `openpty` there returns `OwnedFd` and the terminal
calls take `impl AsFd`, so a pty slave reaches a child's stdin with no
`from_raw_fd` conversion and `unsafe_code = "forbid"` holds. `serialport` keeps
`nix 0.26` in the lock, so the lock carries both; the duplicate is accepted
rather than adding an unsafe conversion. `signal-hook` is new. No `windows-sys`,
`crossterm` or `libc` call is added, and `Cargo.lock` changes because of these
two dependencies: it gains `signal-hook`, `nix 0.27`, and their transitive
`errno`/`windows-sys`, which nothing here calls.

## D7 Tests

- Unit tests: the escape machine over single reads, read boundaries, a pending
  prefix at end of input, `Ctrl-A` followed by `Ctrl-C`/`Ctrl-A`/other bytes, a
  terminator with bytes before and after it in one read, and no-emit reads
  producing no notification.
- Integration tests in `crates/hand/tests/channel_attach_raw.rs`, driving the
  real binary with stdin on a pty supplied by `nix::pty::openpty`:
  - the pty is observably raw after the acknowledgement and before any output;
  - `Ctrl-A Ctrl-A` produces exactly one `0x01` on the wire;
  - `Ctrl-C`, `Ctrl-D`, `Ctrl-Z` and `Ctrl-\` typed alone arrive as data and do
    not end the process;
  - `Ctrl-A Ctrl-C` exits 0 and leaves `termios` equal to the snapshot taken
    before the process started;
  - a structured daemon error also leaves `termios` equal to that snapshot;
  - `SIGTERM` exits with status 143 and leaves `termios` equal to that snapshot.
- Regression without a terminal: stdin from a pipe carrying `0x01`, `0x03` and
  arbitrary bytes reaches the stand-in daemon byte-exact, and EOF still ends the
  attachment with status 0.
- `--record`, `--json` and `--tail` cases keep their existing assertions in
  `crates/hand/tests/channel_attach.rs`; the raw suite adds one case where
  replay and recording coexist with raw mode.
- Both signals and the terminal restore are asserted per signal: `SIGINT` 130,
  `SIGTERM` 143, `SIGHUP` 129, `SIGQUIT` 131, each with the pre-start `termios`.
- A piped attachment sent `SIGTERM` dies by signal, with no exit status, which is
  what proves no handler was installed for non-terminal stdin.
- No test forces a restore failure: that path needs fault injection, so it stays
  unexercised and the `Drop` fallback covers the panic case beside it.
- The raw suite keeps its own lean stand-in instead of extracting the one in
  `channel_attach.rs`; roughly 230 lines are duplicated and may drift, and only
  the genuinely shared `tests/common/` seam is shared.
- Verification: `TMPDIR=/tmp/t cargo test -p hand --test channel_attach_raw`,
  `TMPDIR=/tmp/t cargo test -p hand --bin hand attach`, and the full
  `TMPDIR=/tmp/t cargo test --workspace` before Gate 3.

## D8 Documentation

- `doc/design.md`: the attach bullet gains raw mode, the escape sequences, the
  restore paths and the non-terminal rule; §1.3 adds the two crates.
- `README.md`: an "Attaching to a channel" section states that attach is raw,
  that `Ctrl-A Ctrl-C` exits, that `Ctrl-A Ctrl-A` sends a literal `0x01`, and
  that control bytes are data — so scripts keep pipe semantics unchanged.
- `hand channel attach --help` mentions the exit sequence, without new flags.
