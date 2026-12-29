# Proposal

## Why

`hand call <FUNCTION>` can only invoke zero-argument functions on a board's MicroPython REPL (`<FUNCTION>()`), forcing product plugin scripts to hardcode every pin, relay channel, voltage, duration or register address into separate parameterless wrapper functions. Allowing positional scalar arguments to travel from the CLI through `device.run` to the REPL lets one function definition serve parameterized board actions while preserving the daemon's script-digest caching, 5 s turn budget and injection-free REPL framing.

## What Changes

- **`hand call <FUNCTION> [ARGS]... [--device <DEVICE>] [--json]`** accepts zero or more positional arguments after `<FUNCTION>`, with `allow_negative_numbers` enabled so negative decimal numbers (`-5`, `-0.25`) need no `--` separator while unknown flags (`--foo`, `-x`) are still rejected by the parser with exit status `2`. Standard `--` passes arbitrary hyphen-prefixed strings as positional arguments.
- **Closed, frozen scalar ladder in the CLI parser.** Each positional argument string `S` is classified in exact order before any endpoint or daemon is touched:
  1. Exact `"true"` or `"True"` -> boolean `true`
  2. Exact `"false"` or `"False"` -> boolean `false`
  3. Exact `"null"` or `"None"` -> `null`
  4. Starts with `"` -> parsed as a single JSON string literal into its unescaped string value; any unclosed, trailing or malformed JSON string starting with `"` is rejected by the argument parser with exit status `2` before any daemon is contacted
  5. `0x` followed by 1 to 16 ASCII hexadecimal digits whose unsigned value fits in `i64` (`0..=i64::MAX`) -> integer (`i64`)
  6. JSON integer grammar (`-?(0|[1-9][0-9]*)`) whose value fits in `i64` -> integer (`i64`)
  7. JSON number grammar with a fractional or exponent part whose value parses as a finite `f64` -> floating-point (`f64`)
  8. Everything else (including leading-zero decimals such as `007` or `05B8FFD649769855`, `+5`, `1_000`, `0b10`, `.5`, `1.`, `0X...`, integers outside `i64`, non-finite floats `1e400`/`nan`/`inf`, and strings containing `=` such as `mode=dfu`) -> string (`S` verbatim)
- **Explicit deferral of keyword arguments (`key=value`) and composite types.** This change supports positional scalar arguments only; Python keyword arguments (`IDENT=VALUE`) and list/dict arguments are explicitly deferred so strings containing `=` remain unambiguous barewords without extra shell quoting.
- **Typed `args` on `device.run`.** `DeviceRunParams` gains an optional `args: Vec<CallArg>` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`), where `CallArg` is a scalar JSON value (`null`, `bool`, `i64`, finite `f64`, or `String`). Arrays and objects inside `args` are rejected at decode time as `invalid-request`. When `args` is empty it is omitted from the wire so zero-argument `hand call` and `hand download`'s `pre_download`/`post_download` hooks send the exact wire payload they send today. When a call carrying non-empty `args` is refused as `invalid-request` by an older daemon that predates `args`, the CLI reports `ipc-unavailable` with a hint to restart the daemon.
- **Deterministic, injection-free Python literal rendering in the daemon.** Raw argument text from the caller is never interpolated into the REPL expression. The daemon renders each `CallArg` into its canonical Python literal (`None`, `True`, `False`, base-10 integer, finite `f64` with a decimal point or exponent, and single-quoted Python string `'...'` with `\`, `'`, and every control byte `\x00`..`\x1f` and `\x7f` escaped as ASCII escape sequences so raw-REPL control bytes `Ctrl-A`..`Ctrl-D` can never appear in the framed payload), then sends `<FUNCTION>(<arg1>, <arg2>, ...)`.
- **Unchanged output, caching, budget and failure contracts.** `DeviceRunResult` keeps its exact eight members (`hw_id`, `function`, `source`, `document`, `script`, `stdout`, `truncated`, `injected`) with `function` carrying the bare function identifier. Script SHA-256 digest tracking, VM state preservation across calls, warm-up turns, the 5 s shared call budget, the 1 MiB capture cap, and `TypeError`/`ValueError` traceback reporting as `config-invalid` remain unchanged.
- **`hand --skill`, `README.md` and `doc/design.md` updates.** Document `hand call <FUNCTION> [ARGS]...`, the scalar ladder, the `--` escape for flag-like strings, and the per-shell quoting table (`bash`/`zsh`, PowerShell 7.3+, Windows PowerShell 5.1, `cmd.exe`) for passing numeric/boolean-looking strings via the `"..."` JSON string escape hatch.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `product-plugin`: `hand call` accepts positional `[ARGS]...`, validates and classifies each argument through the frozen scalar ladder before contacting any daemon, renders typed arguments into safe Python literals on the board's MicroPython REPL, and explicitly defers keyword arguments (`key=value`).
- `ipc-protocol`: `device.run` accepts `{device?, function, args?, cwd}` where `args` is an optional array of JSON scalars omitted when empty, rejects non-scalar `args` entries or unknown members before serving any turn, and maps an older daemon's rejection of `args` to `ipc-unavailable`.
- `skill-manual`: `hand --skill` documents positional `[ARGS]...` on `hand call`, the scalar inference rules, `--` for hyphenated arguments, and the cross-shell quoting rules for explicit string literals on Unix and Windows.

## Impact

- Modified:
  - `crates/contracts/src/{device.rs,lib.rs}` (`CallArg`, `DeviceRunParams.args`, Python literal rendering helper and unit tests)
  - `crates/hand/src/{cli.rs,call.rs}` (`Call` positional `args` with `allow_negative_numbers`, scalar parser, old-daemon `args` rejection mapping)
  - `crates/daemon/src/{server.rs,control.rs,repl.rs}` (thread ` &[CallArg]` / rendered expression through `device_run`, `ControlManager::call`, and `ReplBackend::call`)
  - `crates/hand/src/skill.md`, `README.md`, `doc/design.md`
  - `crates/hand/tests/{call.rs,cli_shape.rs,skill_manual.rs}`, `crates/daemon/tests/serve_control.rs`
- Untouched: `crates/control-link/**`, board firmware, `hand download` hook execution (`pre_download`/`post_download` remain zero-argument calls), `DeviceRunResult` and `output::call`.
