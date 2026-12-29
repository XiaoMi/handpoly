# Tasks

## 1. Raw mode and the escape machine

- [x] 1.1 Add the escape machine to `crates/hand/src/attach.rs` as a pure two-state function over `(state, byte)` with unit tests: single read, prefix split across reads, `Ctrl-A Ctrl-A`, `Ctrl-A` + other byte, `Ctrl-A Ctrl-C`, bytes after the terminator in the same read discarded while the bytes before it are emitted, pending prefix at end of input, and a read that emits nothing.

  Verify: `TMPDIR=/tmp/t cargo test -p hand --bin hand attach`

- [x] 1.2 Add raw-mode entry and restore in `crates/hand/src/attach.rs`: decide on stdin being a terminal, `cfmakeraw` plus `VMIN`/`VTIME` through `nix`, keep the original mode, restore explicitly on the ordinary path (failure is `internal`) and best-effort from a `Drop` guard for panics. Add the `nix` dependency with the `term` feature to `Cargo.toml` and `crates/hand/Cargo.toml`.

  Verify: `TMPDIR=/tmp/t cargo test -p hand --bin hand attach && cargo clippy -p hand --all-targets --all-features`

- [x] 1.3 Wire it into `attach::run`: raw after the acknowledgement and before replay, escape filtering only for terminal stdin, exit sequence reusing the end-of-file close path, no `channel.input` notification for a read that emits nothing. Add the `signal-hook` dependency and the restore-then-exit thread for `SIGINT`, `SIGTERM`, `SIGHUP` and `SIGQUIT`, started only when raw mode is entered.

  Verify: `cargo build -p hand && TMPDIR=/tmp/t cargo test -p hand --test channel_attach && grep -c 'signal-hook' Cargo.toml crates/hand/Cargo.toml`

## 2. Tests

- [x] 2.1 Add `crates/hand/tests/channel_attach_raw.rs` driving the real binary on a pty from `nix::pty::openpty`: raw mode is observable before output, `Ctrl-A Ctrl-A` delivers one `0x01`, `Ctrl-C`/`Ctrl-D`/`Ctrl-Z`/`Ctrl-\` arrive as data without ending the process, `Ctrl-A Ctrl-C` exits 0 with `termios` equal to the pre-start snapshot, a structured daemon error restores it, and `SIGTERM` exits 143 with it restored. Share the stand-in endpoint by extracting it into `crates/hand/tests/common/` if that is smaller than duplicating it; do not change `channel_attach.rs` assertions.

  Verify: `TMPDIR=/tmp/t cargo test -p hand --test channel_attach_raw`

- [x] 2.2 Add the non-terminal regression and the coexistence case: stdin from a pipe carrying `0x01`, `0x03` and arbitrary bytes reaches the daemon byte-exact and EOF still ends the attachment with status 0; a pty attachment with `--tail`, `--record` and `--json` still replays before live bytes, records received bytes only, and emits one JSONL object per payload.

  Verify: `TMPDIR=/tmp/t cargo test -p hand --test channel_attach_raw && TMPDIR=/tmp/t cargo test -p hand --test channel_attach && TMPDIR=/tmp/t cargo test -p hand --test channel_commands`

## 3. Documentation

- [x] 3.1 Document raw attach in `doc/design.md` (§1.3 stack rows, §2 attach bullets: raw default, escape sequences, restore paths, non-terminal rule) and `README.md` (attach usage: exit with `Ctrl-A Ctrl-C`, literal `0x01` with `Ctrl-A Ctrl-A`, control bytes are data, pipes unchanged); add one line to the `channel attach` help text in `crates/hand/src/cli.rs` without adding a flag.

  Verify: `rg -n 'Ctrl-A' doc/design.md README.md crates/hand/src/cli.rs && cargo build -p hand && ./target/debug/hand channel attach --help | rg -n 'Ctrl-A'`

## 4. Gates

- [x] 4.1 Run the full quality gate and confirm no unrelated file changed.

  Verify: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets && TMPDIR=/tmp/t cargo test --workspace && cargo doc --workspace --no-deps --document-private-items && openspec validate add-raw-attach --strict && git status --short`

`Cargo.lock` is part of this change: the two new dependencies cannot be added
without it.

## 5. Gate 2 nits

- [x] 5.1 Order and cost: install the signal handlers before the terminal is put into raw mode, so no signal can kill the process with a raw terminal, and keep the non-terminal pass-through free of the per-read allocation the escape path introduced.

  Verify: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets && TMPDIR=/tmp/t cargo test -p hand --bin hand attach && TMPDIR=/tmp/t cargo test -p hand --test channel_attach && TMPDIR=/tmp/t cargo test -p hand --test channel_attach_raw`

- [x] 5.2 Test evidence: prove raw mode was entered before the daemon error is answered, assert `SIGINT` 130, `SIGHUP` 129 and `SIGQUIT` 131 with the terminal restored beside the existing `SIGTERM` 143, and make the `VMIN`/`VTIME` claim in the raw-mode check say only what it proves.

  Verify: `TMPDIR=/tmp/t cargo test -p hand --test channel_attach_raw && TMPDIR=/tmp/t cargo test -p hand --bin hand attach`

- [x] 5.3 Pin the non-terminal signal rule: a piped attachment sent `SIGTERM` must die by signal, with no exit status, which is what proves the handlers were never installed for stdin that is not a terminal.

  Verify: `TMPDIR=/tmp/t cargo test -p hand --test channel_attach_raw`
