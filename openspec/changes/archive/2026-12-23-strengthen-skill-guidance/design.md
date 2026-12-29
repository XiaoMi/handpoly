# Design

## Context

`Cli` in `host/crates/hand/src/cli.rs` derives `clap::Parser` with `about` and `after_help` attributes and no custom template. This workspace builds clap with `default-features = false` and without `wrap_help`, so clap's `wrap` is a no-op and explicit `\n` sequences in a help template or attribute are emitted verbatim. Clap's default help template is `{before-help}{about-with-newline}\n{usage-heading} {usage}\n\n{all-args}{after-help}`: `{about-with-newline}` emits `about` plus one `\n`, and the literal `\n` that follows produces the single blank line before `Usage:`. Bare `hand` dispatch already calls `Cli::command().write_help(&mut stderr)`, so it renders through the same template as `--help` and `-h`.

## Goals / Non-Goals

**Goals:**

- Render the exact tagline and exact three-line agent block with the settled blank lines, above `Usage:`, for both `-h` and `--help` and for bare `hand`'s stderr help, without changing `about` from the exact tagline string.
- Keep the rest of the help layout (`Usage:`, command list, options, human `after_help` summary) identical to clap's default output.

**Non-Goals:**

- No changes to runtime dispatch, `--skill` output, subcommand help or exit statuses.

## Decisions

- **D1: Set `help_template` on `Cli` rather than `before_help` or a multi-line `about`.**
  `before_help` renders *above* `{about-with-newline}`, which would put the agent block above `Hardware Automation aNd Debugger` instead of directly under it. Putting the block into `about` would violate the settled `about = "Hardware Automation aNd Debugger"`.
  Use a `help_template` equal to clap's default template with the block inserted between `{about-with-newline}` and `{usage-heading}`:
  `"{before-help}{about-with-newline}\nAI agents: Run `hand --skill` once before other `hand` commands.\nIt is offline and side-effect-free. One read gives this build's full manual\n(workflows, `--json`/error contracts, platform rules) instead of `--help` exploration.\n\n{usage-heading} {usage}\n\n{all-args}{after-help}"`.
  With `about = "Hardware Automation aNd Debugger"`, `{about-with-newline}` plus the template's first `\n` yields the blank line after the tagline, the three `\n`-separated lines render verbatim, and the `\n\n` before `{usage-heading}` yields the blank line above `Usage:`. Keeping `{before-help}` at the start preserves clap's default template verbatim apart from the inserted block. Because neither `long_about` nor `after_long_help` is set, `-h` and `--help` render identically through this template, and `write_help` for bare `hand` uses it too.

- **D2: Trim only the trailing agent pointer from `after_help` and update the `--skill` doc comment.**
  Drop the trailing `\n\nAgent? Run: hand --skill` suffix from the existing `after_help` string, leaving every character of the human command summary unchanged; `{after-help}` in D1's template still prints it below the options. Replace the `skill` field's `///` summary with `Print the complete offline agent manual (agents: run this first)` (doc comment, satisfying the no-non-rustdoc-comments rule). Update `host/crates/hand/Cargo.toml` `description` to the same tagline string.

- **D3: Assert exact block-and-position substrings on normalized help in both host suites.**
  In `cli_shape.rs` (`the_manual_and_the_bare_invocation`), keep the existing `exe_name` normalization and `Usage: {exe_name}` check. For both `--help` and `-h`, assert the normalized output contains `Hardware Automation aNd Debugger\n\n<exact 3-line block>\n\nUsage:` (one contiguous substring proves the tagline, both blank lines, the exact block and placement before `Usage:`), does not contain `Agent? Run: hand --skill` or `HAND PC SDK command line`, and keeps every existing bare-`hand` check (`stderr == help` after normalization, exit `2`, empty stdout, `Usage: hand`, `Commands:`, no `error:`). In `windows_skill.rs` (`the_help_pointer_and_the_manual_cover_the_command_tree` and, where bare `hand` is checked, `skill_prints_the_manual_and_stands_alone`), assert the same `Hardware Automation aNd Debugger\n\n<exact 3-line block>\n\nUsage:` substring on `--help` stdout (and `-h`), and on bare-`hand` stderr after normalizing the binary's file name to `hand` (or against the raw stderr `Usage:` line), keeping all existing checks intact.

## Risks / Trade-offs

- [Custom `help_template` drifts from clap defaults if clap changes its default template] → Reuse clap's current default template verbatim apart from the inserted block, and rely on existing `cli_shape.rs` assertions over `Commands:`, flags and `after-help` content to catch layout regressions.
- [Native Windows suite cannot execute on a Linux-only host] → Cross-compile-check the Windows test target (`cargo clippy -p hand --test windows_skill --target x86_64-pc-windows-gnu -- -D warnings`) locally and record native Windows execution as Not verified / owed to CI.
