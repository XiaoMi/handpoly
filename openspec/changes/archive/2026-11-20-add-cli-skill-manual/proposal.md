# Proposal

## Why

Agents drive `hand` today by stitching together `--help` output from a dozen
subcommands, guessing the JSON conventions and the lazy-daemon behavior along
the way. Modern agent-facing CLIs such as `hc` publish one self-contained
manual (`hc --skill`) an agent reads once and then works from. `hand` has no
such entry point, so every agent session re-discovers the CLI piecemeal and
often misses contracts (exit statuses, structured stderr errors, `--json`
shapes) that the specs already fix.

## What Changes

- Add a top-level `hand --skill` flag that prints one agent-facing Markdown
  manual to stdout and exits `0`. It is fully offline: no daemon is started or
  probed, no state directory is resolved, no hardware is enumerated.
- The manual is a versioned document in the repository, embedded at compile
  time, covering: what `hand` is, the output/exit/error contracts, every
  subcommand group (`daemon`, `device`, `channel`, `call`, `download`,
  `plugin`) with agent-usable examples, and the platform-specific `attach`
  behavior on Unix and Windows.
- `--skill` stands alone: combining it with a subcommand is an argument error
  (exit `2`) decided by the parser before any work starts. `hand` with neither
  a subcommand nor `--skill` keeps today's parser rejection.
- `hand --help` gains a one-line pointer (`Agent? Run: hand --skill`), matching
  the `hc` convention.
- Docs-only (human ruling 2026-11-20): the stale Windows `channel attach`
  help text is corrected to the channel-management behavior, so the help and
  the manual agree on both hosts. No runtime change.

Out of scope (deferred): machine-readable schema output, per-subcommand skill
sections, generating the manual from the clap tree at runtime.

## Capabilities

### New Capabilities

- `skill-manual`: the self-contained agent manual the CLI publishes about
  itself — how it is requested, what it must cover, and the guarantee that it
  stays in step with the command tree.

### Modified Capabilities

(none — `cli-conventions` already binds output, error and exit behavior; the
manual is a document, not a result object, and its own capability states its
framing. No existing requirement changes.)

## Impact

- `crates/hand/src/cli.rs`: `Cli` gains the flag; dispatch prints the manual
  before any endpoint work.
- New embedded document under `crates/hand/` (e.g. `src/skill.md`), reviewed
  like code.
- `crates/hand/tests/`: new integration tests `skill_manual.rs` (Unix) and
  `windows_skill.rs` (Windows), plus the flag and help-pointer assertions in
  `cli_shape.rs`.
- No daemon, contracts, control-link or IPC changes; no new error kinds; no
  new dependencies. Identical behavior on Windows and Linux/macOS.