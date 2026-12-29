# Run a plugin script over the REPL

## Why

`hand plugin check` says what a document would build, `hand device provision` puts
that package on a board and `hand plugin info` reports what the board holds - but
nothing runs the product's code. The board's MicroPython REPL is the only place a
plugin script can execute, and it is reachable from the host: USB interface 0
enumerates beside the control interface with the same board serial. Today a person
reaches it with `mpremote` or a terminal, hand-copies the script, and loses both
the provenance of the bytes and the board's answer the moment the terminal scrolls.

The daemon already owns board identity and one session per board, and the control
link already gives it the board's copy of the package. What is missing is one
command that picks the script, executes it over the REPL, and reports stdout and
stderr apart - so an operator can see which script ran, from where, and what it
said.

## What changes

- **`hand plugin run --device <HW_ID> [--json]`** executes one board's plugin
  script over the MicroPython REPL and reports the sources and the result. It
  reaches the board through the daemon, which it starts lazily when none answers;
  it opens no port itself and sets no deadline of its own.
- **Local first, board copy as fallback.** The script is the one the board's own
  configuration names: the `*.json` file that declares the board -> its `plugin`
  member -> the document's `script`. Only when that configuration is absent (no file, no `plugin` member,
  or the document or script does not exist) does the command take the script
  section of the board's `/product/plugin.pkg` over the control session. A local
  file that exists but fails a rule is an error naming the file - never a quiet
  fallback to a copy the operator did not ask for.
- **One new daemon method, no board method.** `device.run {hw_id}` answers
  `{hw_id, source, document, script, stdout, truncated}`, served as one turn of
  that board's session so the run is serialized with `device status`,
  `device.provision` and `device.read` for the same board. The board protocol is
  untouched: the fallback read is the `fs.get` loop the daemon already performs,
  and the script arrives through the REPL interface, which is not the control
  protocol at all.
- **The daemon holds the REPL port too.** A read-only projection maps `hw_id` to
  the port USB interface 0 enumerates. The handle is opened by the first run, held
  across runs beside the control port, and dropped when an exchange ends without
  both delimiters before the budget expired, when the session is forgotten, or when
  the daemon stops, so the board has one owner per session and no two commands
  interleave on it.
- **MicroPython raw REPL, stdout and stderr apart.** The script is sent between
  `Ctrl-A` and `Ctrl-D`; the reply `OK<stdout>\x04<stderr>\x04>` is split at its
  delimiters, so what the script printed and what it raised never merge. The
  script's execution is bounded by a fixed 5 s budget, on expiry of which the
  daemon interrupts with `Ctrl-C` and drains. No soft reset is sent, before or after: the board's own
  state, and its VM, are left as the run found them.
- **A traceback is a failure.** Non-empty stderr, when the 5 s budget did not expire
  first, means the script raised: the command exits non-zero with a structured
  `config-invalid` naming the source and carrying the traceback up to the cap
  (saying when it cut it), and stdout stays empty. An expired run reports the
  budget failure instead, whatever its drained stderr holds. Success prints the run's
  facts - or, with `--json`, one object with `hw_id`, `source`, `document`,
  `script`, `stdout` and `truncated`. Captured stdout is capped at 1 MiB and the
  cap is reported, so a script that prints without end cannot fill the host.
- **No new error kind.** No board, no REPL port, an unopenable port and a
  transport failure are `channel-not-found` or `channel-offline`; a local fault,
  an absent or invalid board package, and a raised script are `config-invalid`;
  the expired budget is `channel-client-too-slow`, the one existing kind about a
  party that failed to keep up; an older daemon is `ipc-unavailable`.

## Impact

- New: `crates/daemon/src/repl.rs`, `crates/hand/src/plugin_run.rs`,
  `crates/hand/tests/plugin_run.rs`.
- Modified: `crates/contracts/src/{device,lib}.rs` (the method name and its two
  shapes), `crates/daemon/src/discovery.rs` (the interface-0 projection),
  `crates/daemon/src/control.rs` (the run turn and the held REPL handle),
  `crates/daemon/src/plugin.rs` (which local script a board names),
  `crates/daemon/src/server.rs` (dispatch and the failure table),
  `crates/daemon/src/lib.rs`, `crates/daemon/src/{identity,channel/config}.rs`
  (visibility only, so the run reuses the loaders' rules instead of copying them),
  `crates/daemon/tests/serve_control.rs`,
  `crates/hand/tests/common/mod.rs`, `crates/hand/src/{cli,output,lib}.rs`,
  `doc/design.md` and `README.md`.
- Untouched: `crates/control-link/**` (no board method, no protocol version
  change), `crates/contracts/src/error.rs` apart from one doc comment on an
  existing kind (no kind added), `hand-fw` and its
  MicroPython build, every other change.
