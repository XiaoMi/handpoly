# Design

## Context

See proposal.md - Why. The CLI is one clap `Parser` in
`crates/hand/src/cli.rs` with a required subcommand; every daemon-reaching
command path starts at `Endpoint::resolve()` and may lazily start a daemon
(`channel set` and `plugin check` are offline). `hc --skill` is the
precedent: a top-level flag printing a curated Markdown manual. The workspace
denies warnings and unsafe code; behavior must be identical on Windows and
Linux/macOS.

## Goals / Non-Goals

**Goals:**

- One curated, versioned manual an agent can read once and work from.
- A print path that touches no endpoint, directory, daemon or hardware.
- A cheap automated guard against the manual drifting from the command tree.

**Non-Goals:**

- No runtime generation of prose from clap, no JSON schema output, no
  per-subcommand `--skill`.
- No change to any existing command's behavior, including bare `hand`.

## Decisions

### D1: A top-level flag, not a `skill` subcommand

`Cli` gains `#[arg(long)] skill: bool` and its subcommand becomes
`Option<Command>`, with clap's `args_conflicts_with_subcommands = true` so
`hand --skill daemon status` is an `ArgumentConflict` rejected with exit `2`
before dispatch. Bare `hand` no longer fails inside clap automatically, so
`run()` reproduces today's rejection: with a required subcommand and no
arguments, clap 4.6.7 prints the help text to stderr and exits `2` (no
`error:` line) - verified against a baseline binary, not a `MissingSubcommand`
error line. `run()` raises the same help-on-missing-subcommand diagnostic
from dispatch, keeping stdout empty.

Alternatives: a `hand skill` subcommand (rejected: the user asked for
`--skill`, `hc` set the convention, and a subcommand would join the command
list the shape tests enumerate); keeping the subcommand required and
pre-scanning argv for `--skill` (rejected: a hand-rolled parser beside clap
breaks the one-spelling rule and mis-handles `--`).

### D2: A static document embedded at compile time

The manual lives at `crates/hand/src/skill.md`, reviewed like code, and is
embedded with `include_str!`. This gives byte-identical output per build on
every host for free, keeps the file diffable, and lets prose carry what clap
help cannot: workflows, contracts, cross-host notes. The version is not
interpolated into the text; `hand --version` already answers that and the
document stays plain Markdown.

Alternative: render from the clap tree at runtime (rejected: produces a
reference dump, not a manual, and duplicates `--help`).

### D3: The print path bypasses every endpoint concern

`dispatch` checks `skill` first and writes the document to stdout, returning
`0`. It never calls `Endpoint::resolve`, directory checks, probing or
spawning, and it does not go through `output.rs` result formatting: the manual
is a document, not a result object, so `--json` does not apply (and
`hand --skill --json` is already an argument error, `--json` being a
subcommand flag). A stdout write failure is an execution failure (`1`) with
the usual structured stderr error, except a broken pipe, which is a quiet
success - the established `output.rs` pattern.

### D4: Drift is caught by a shape test, not by generation

A new integration test (`crates/hand/tests/skill_manual.rs`) asserts: every
command group listed by `--help`, other than the implicit `help` subcommand,
appears in the manual; the contract keywords (`--json`, exit statuses
including `attach`'s signal and console-event exits, `kind`) and the
lazy-start set (`device list`, `device setup`, `device status`, `call`,
`download`, `plugin info`, `channel ls/read/attach/send`) and the attachment
facts channel-management fixes (escape prefix, end of input) are present; stdout-only, exit `0`, byte-identical reruns; offline
guarantees (no daemon socket appears in the sandbox, an unusable runtime
directory does not matter, and with `XDG_STATE_HOME`/`XDG_CONFIG_HOME`/`HOME`
all unset the manual still prints - a resolve or probe of the state location
would fail). The content itself is kept
honest by review, like any spec-adjacent prose.

The flag-shape assertions live where their hosts run them: `cli_shape.rs`
pins `--skill` alone (exit `0`, stdout-only), the flag/subcommand conflict
exit `2`, bare `hand`'s help-on-missing-subcommand rejection (help text on
stderr, no `error:` line) and the `--help` pointer (tasks 1.1/1.2);
`windows_skill.rs` mirrors them on Windows (task 2.3).

The Windows home for these guards is `crates/hand/tests/windows_skill.rs`
(`#![cfg(windows)]`, human ruling 2026-11-20): `cli_shape.rs` and the shared
Sandbox are Unix-only, and `--skill` touches no endpoint, so the Windows file
drives the binary with `assert_cmd` directly - no named-pipe harness. It
covers: exit `0` stdout-only, byte-identical reruns, conflict exit `2` and
bare-`hand` exit `2` with the help-on-missing-subcommand diagnostic, the help
pointer, the manual's content keywords,
and the offline contract - `XDG_STATE_HOME`/`XDG_CONFIG_HOME` cleared (they
outrank `HOME` on every host) and `LOCALAPPDATA`/`APPDATA`/`HOME` pointed at
fresh temp directories that stay empty, plus the unusable-location case: the
state variable pointed under a regular file still prints the manual with
exit `0`; the resolution-failure case: with `XDG_STATE_HOME`,
`XDG_CONFIG_HOME`, `HOME`, `LOCALAPPDATA` and `APPDATA` all unset the manual
still prints with exit `0`; and `hand channel attach --help` contains the
phrases `held raw`, `Ctrl-A Ctrl-C`, `Ctrl-A Ctrl-A`, `control bytes are
data` and `end of input`, guarding task 1.3's correction. On Linux the target compiles empty; its full run belongs to the
Windows gate (task 3.2). The Unix-only `skill_manual.rs` carries
`#![cfg(unix)]` like its neighbours and runs under the Unix gate (task 3.1).

### D5: Manual outline

1. What `hand` is; one-paragraph mental model (CLI → daemon → board).
2. Contracts: `--json` one object, payload-only stdout, exit `0`/`1`/`2`
   plus `attach`'s `128 + signal` on Unix and the platform's own status on a
   Windows console event, structured stderr error (`kind`, `message`,
   `hint`), the lazy-start set (`device list/setup/status`, `call`,
   `download`, `plugin info`, `channel ls/read/attach/send` - `channel set`
   and `plugin check` are offline), live-reading exit rule.
3. Command tour with agent-usable examples: `daemon start/status/stop`,
   `device list/setup/status`, `channel ls/read/send/set/attach`, `call`,
   `download`, `plugin check/info`.
4. `attach` as channel-management fixes it: raw terminal and the `Ctrl-A`
   escape prefix on both hosts, end of input ends the attachment everywhere.
   The stale Windows `channel attach` help text in `cli.rs` is corrected by
   task 1.3 (human ruling 2026-11-20, docs-only) so the help and the manual
   agree on both hosts; until then the channel-management spec is the
   authority, with `attach.rs` as corroborating code.
5. Typical agent workflows: discover → setup → call/download → read logs.
6. Pointers: `hand <command> --help`, `hand --version`.

## Risks / Trade-offs

- [Manual drifts as commands evolve] → D4 shape test fails on a new top-level
  command; deeper drift is a review concern, stated in the document's own
  header comment.
- [Manual too long for agent context] → keep it a manual, not a reference:
  examples plus contracts, deferring exact arguments to per-command `--help`.
- [clap conflict semantics differ from expectation] → tests pin
  `--skill <subcommand>` and bare `hand` to exit `2` on both hosts.