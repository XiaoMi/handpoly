# Proposal

## Why

Today an agent reading `hand --help` finds only a trailing `Agent? Run: hand --skill` line at the very bottom of a long command summary, after it has already read the command lists, and the top tagline still says `HAND PC SDK command line` instead of the project's brand expansion. Putting an explicit AI-agent instruction at the top of help, before `Usage:`, makes agents read the offline manual first instead of exploring `--help` pages.

## What Changes

- Top-level `about` and `host/crates/hand/Cargo.toml` package `description` become `Hardware Automation aNd Debugger`.
- Top-level help (`hand --help` and `hand -h`) shows the exact three-line AI-agent block directly under `Hardware Automation aNd Debugger` and above `Usage:`, with a blank line on each side:
  ```text
  AI agents: Run `hand --skill` once before other `hand` commands.
  It is offline and side-effect-free. One read gives this build's full manual
  (workflows, `--json`/error contracts, platform rules) instead of `--help` exploration.
  ```
- The trailing `Agent? Run: hand --skill` line is removed from `after_help`; the human-oriented command summary in `after_help` stays unchanged.
- The `--skill` option help becomes `Print the complete offline agent manual (agents: run this first)`.
- `README.md` and `README.zh-CN.md` FAQ wording describes the new top-of-help guidance instead of quoting `Agent? Run: hand --skill` or placing the pointer at the bottom.
- Unix (`cli_shape.rs`) and Windows (`windows_skill.rs`) tests guard the brand line, the pointer and its position before `Usage:` alongside the existing bare-`hand` and executable-name checks.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `skill-manual`: Requirement `The help points an agent at the manual` now requires the explicit AI-agent instruction to run `hand --skill` before other `hand` commands above `Usage:`, rather than merely containing `hand --skill`.

## Impact

- Files touched at implementation time (only): `host/crates/hand/src/cli.rs`, `host/crates/hand/Cargo.toml`, `host/crates/hand/tests/cli_shape.rs`, `host/crates/hand/tests/windows_skill.rs`, `README.md`, `README.zh-CN.md`.
- No changes to runtime dispatch, daemon behavior, `--skill` output or offline/standalone contracts, argument rejection semantics or exit statuses; bare `hand` still exits `2` with this help on stderr, empty stdout and no `error:` line.
- No `--skill` pointer added to subcommand help, and no edit to `host/crates/hand/src/skill.md` or unrelated `HAND PC SDK` strings.
- Native Windows test execution remains owed to CI when only a Linux host is available.
