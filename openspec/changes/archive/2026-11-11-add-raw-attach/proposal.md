# Proposal: raw terminal input for `channel attach`

## Why

`hand channel attach` today leaves the terminal in its default mode: the line
discipline buffers input until Enter, echoes it, and turns `Ctrl-C`, `Ctrl-D`,
`Ctrl-Z` and `Ctrl-\` into signals or EOF instead of bytes. An attachment is a
byte pipe to a serial port, so an interactive user cannot send a control byte, a
bare key, or a partial line — the terminal mangles all of them. Scripts are
unaffected and must stay unaffected.

## What changes

- `hand channel attach` puts its terminal into raw mode whenever stdin is a
  terminal, with no new option and no branch for the previous behaviour.
- `Ctrl-A` becomes the escape prefix: `Ctrl-A Ctrl-C` ends the attachment with
  status 0, `Ctrl-A Ctrl-A` sends one literal `0x01`, and `Ctrl-A` followed by
  any other byte sends that byte.
- The terminal is restored on every exit path: ordinary end, the exit sequence,
  a daemon or local failure, a panic, and `SIGINT`/`SIGTERM`/`SIGHUP`/`SIGQUIT`.
- stdin that is not a terminal is untouched: no termios call, byte-exact
  pass-through, EOF still ends the attachment.
- `--record`, `--json` (JSONL) and `--tail` replay keep their current meaning.

## Out of scope

- No new flag, no `--raw`/`--no-raw` toggle.
- No daemon, protocol, channel-state, or lease change: the daemon already
  accepts arbitrary input bytes.
- No Windows raw-mode implementation; this change makes no Windows claim.
- No terminal resizing, no escape-sequence decoding, no `--record` of stdin.

## Impact

- `crates/hand/src/attach.rs` grows the escape machine, raw-mode entry/restore
  and the signal thread.
- New dependencies: `nix` (safe termios API) and `signal-hook` (safe signal
  iteration); `unsafe_code = "forbid"` stays intact.
- New pty-driven integration tests plus a non-terminal regression test.
- One MODIFIED requirement in `channel-management`; `cli-conventions` is
  unchanged because no command-line surface changes.
