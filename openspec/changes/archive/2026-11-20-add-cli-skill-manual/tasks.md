# Tasks

## 1. The flag and its print path

- [x] 1.1 Add `skill: bool` to `Cli` with `args_conflicts_with_subcommands`,
  make the subcommand optional, print the embedded manual (stub content is
  fine until 2.1) and return `0` before any endpoint work, and reproduce the
  parser's help-on-missing-subcommand rejection for bare `hand` (today's
  baseline: help text on stderr, exit `2`, no `error:` line, stdout empty).
  Extend
  `crates/hand/tests/cli_shape.rs`: `--skill` alone exits `0` with non-empty
  stdout and empty stderr; `--skill` beside a subcommand exits `2`; bare
  `hand` still exits `2` with the help text on stderr (usage and command
  list, no `error:` line) and empty stdout, matching today's rejection.
  Verify: `cargo test -p hand --test cli_shape`
- [x] 1.2 Append the `Agent? Run: hand --skill` pointer to the top-level
  `after_help`; assert it in `cli_shape.rs` without breaking the existing
  help-shape assertions.
  Verify: `cargo test -p hand --test cli_shape`
- [x] 1.3 Docs-only (human ruling 2026-11-20): correct the `#[cfg(windows)]`
  `Attach` doc and the comment above it in `crates/hand/src/cli.rs` to the
  channel-management behavior, conditional on a terminal stdin as the Unix
  doc already is: a terminal is held raw; `Ctrl-A Ctrl-C` exits; `Ctrl-A
  Ctrl-A` sends one 0x01; control bytes are data; end of input ends the
  attachment - and delete the false "Windows has neither a console
  mode to hold nor a prefix to reserve" claim. No runtime change.
  Verify: `cargo test -p hand --test cli_shape && ! grep -q 'neither a console mode to hold' crates/hand/src/cli.rs && ! grep -q 'a control byte included' crates/hand/src/cli.rs && ! grep -q 'its own interrupt handling' crates/hand/src/cli.rs && ! grep -q 'prefix to reserve' crates/hand/src/cli.rs`
  (the corrected Windows help text is asserted in `windows_skill.rs`, task 2.3)

## 2. The manual and its guards

- [x] 2.1 Write `crates/hand/src/skill.md` following design D5: mental model,
  output/exit/error contracts, lazy daemon start, every command group with
  examples, both hosts' `attach` behavior, workflows, pointers; check the
  `attach` section against the channel-management spec (not the stale Windows
  `channel attach` help text), the output/exit/error sections against
  cli-conventions, and the command examples against the current `--help`
  texts.
  Verify: `cargo build -p hand && target/debug/hand --skill | grep -E '^#+ '`
  (the printed section headers cover the D5 outline)
- [x] 2.2 Add `crates/hand/tests/skill_manual.rs` (`#![cfg(unix)]` like its
  neighbours): every command group the top-level help lists, other than the
  implicit `help` subcommand, is named in the manual; contract keywords
  (`--json`, `0`/`1`/`2`, `attach`'s signal/console-event exits, `kind`), the
  lazy-start set (`device list/setup/status`, `call`, `download`,
  `plugin info`, `channel ls/read/attach/send`) and the attachment facts
  channel-management fixes (escape prefix, end of input) present;
  stdout-only with
  empty stderr and exit `0`; byte-identical reruns across working directories;
  no daemon socket created in the sandbox; an unusable runtime location does
  not block it; with every state/config variable unset (`XDG_STATE_HOME`,
  `XDG_CONFIG_HOME`, `HOME`) it still prints the manual with exit `0`, so a
  resolve or probe of the state location would fail the test.
  Verify: `cargo test -p hand --test skill_manual`
- [x] 2.3 Add `crates/hand/tests/windows_skill.rs` (`#![cfg(windows)]`, no
  Unix Sandbox; drive the binary with `assert_cmd`): `--skill` alone exits
  `0` with non-empty stdout and empty stderr; byte-identical reruns; `--skill`
  beside a subcommand exits `2`; bare `hand` exits `2` with the help text on
  stderr (usage and command list, no `error:` line); `--help` contains the
  pointer;
  the manual names every command group the top-level help lists, other than
  the implicit `help` subcommand, and the contract keywords; the offline
  contract holds - `XDG_STATE_HOME`/`XDG_CONFIG_HOME` cleared (they outrank
  `HOME` on every host), `LOCALAPPDATA`/`APPDATA`/`HOME` pointed at fresh temp
  directories that stay empty, and the state variable pointed under a regular
  file still prints the manual with exit `0`; with every state/config variable
  unset (`XDG_STATE_HOME`, `XDG_CONFIG_HOME`, `HOME`, `LOCALAPPDATA`,
  `APPDATA`) it still prints the manual with exit `0`; `hand channel attach
  --help` contains the phrases `held raw`, `Ctrl-A Ctrl-C`, `Ctrl-A Ctrl-A`,
  `control bytes are data` and `end of input`.
  Verify: `cargo test -p hand --test windows_skill` (on Linux the target
  compiles empty and passes; the full assertions run under task 3.2)

## 3. Cross-host verification

- [x] 3.1 On this Linux host: full workspace gates pass.
  Verify: `cargo clippy --workspace --all-targets && cargo test --workspace && cargo doc --workspace --no-deps --document-private-items`
- [x] 3.2 On a Windows host: the same three commands pass, including the new
  windows_skill tests. If no Windows host is reachable in this session, record
  the run as an explicit pending item in the report rather than marking it
  done.
  Verify: `cargo clippy --workspace --all-targets && cargo test --workspace && cargo doc --workspace --no-deps --document-private-items` (on Windows)
  Verified 2026-11-20 on native Windows 11 (`x86_64-pc-windows-msvc`) at
  `706406b805f1a4992ea75ae11982a2527106f0c9`: all three gates exited 0;
  workspace tests passed 615/615 (0 failed, 0 ignored), including all four
  `windows_skill` tests and the Windows console and named-pipe suites.
  `cargo fmt --check` and a separate `windows_skill` run also passed.