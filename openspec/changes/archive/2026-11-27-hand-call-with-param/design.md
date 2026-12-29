# Design

## Context

See `proposal.md` for motivation and scope. Today:

- `Command::Call` in `crates/hand/src/cli.rs` takes `function: String` (`function_arg`), `--device` (`board_selector_arg`) and `--json`, and dispatches to `call::run(&function, device.as_deref(), json)`.
- `DeviceRunParams` in `crates/contracts/src/device.rs` is `{ device: Option<String>, function: String, cwd: String }` with `#[serde(deny_unknown_fields)]`. Both `hand call` (`crates/hand/src/call.rs`) and `hand download`'s hook runner (`LeaseSession::run` in `crates/hand/src/client.rs`) construct it.
- `device_run` in `crates/daemon/src/server.rs` forwards `function: &str` into `ControlManager::call` (`crates/daemon/src/control.rs`), which enqueues `Turn::Call { source, function, repl_port, reply }` on the board's session worker and calls `ReplBackend::call(script, &function, CALL_BUDGET)` (`crates/daemon/src/repl.rs`).
- `Framed::call_turn` in `crates/daemon/src/repl.rs` builds `let expression = format!("{function}()");` and sends `expression.as_bytes()` followed by `Ctrl-D` (`\x04`) inside raw-REPL mode (`Ctrl-A` .. `Ctrl-B`).

## Goals / Non-Goals

**Goals:**

- Parse positional CLI arguments deterministically into typed scalars before any endpoint or daemon is touched, failing malformed syntax with exit status `2`.
- Keep the IPC contract strictly typed so raw caller text never reaches the REPL expression builder and raw-REPL framing bytes (`\x01`..`\x04`) can never be injected.
- Preserve wire compatibility for zero-argument calls and download hooks (`args` omitted when empty), and translate an older daemon's rejection of `args` into `ipc-unavailable` with the existing restart hint.
- Prove each rule at the lowest layer that owns it: scalar ladder and parser rejections in `hand`, wire serialization and Python literal rendering in `hand-contracts`, and REPL turn framing and RPC handling in `hand-daemon`.

**Non-Goals:**

- Keyword arguments (`IDENT=VALUE`) on `hand call` or `kwargs` on `device.run` (explicitly deferred so barewords containing `=` need no quoting).
- Composite argument types (lists, dicts, tuples) or arbitrary Python expressions on the command line.
- Passing arguments to `pre_download` or `post_download` hooks in `hand download`.
- Changing `DeviceRunResult` or the eight-member output of `hand call`.

## Decisions

**D1 — Positional `[ARGS]...` on `Command::Call` uses `allow_negative_numbers = true`, not `allow_hyphen_values`.**
`Command::Call` adds:
```rust
#[arg(value_name = "ARGS", value_parser = call_arg, allow_negative_numbers = true)]
args: Vec<CallArg>,
```
`clap`'s `allow_negative_numbers = true` lets negative decimal numbers (`-5`, `-0.25`) pass as positional arguments without `--`, while still rejecting unknown flags (`--unknown`, `-x`) before `--` with exit status `2`. Standard `--` stops flag scanning so hyphen-prefixed strings (`--device`, `-v`) and negative scientific-notation floats (`-1e-3`, which `clap_lex::is_number` does not classify as a bare negative number) pass after `--` and still run through `call_arg`.
Rejected: `allow_hyphen_values = true` — it would silently swallow misspelled flags after `<FUNCTION>` as positional string arguments instead of exiting `2`.
Rejected: `key=value` keyword arguments in v1 — they steal bareword strings containing `=` (such as `mode=dfu` or `AT+BAUD=115200`) and force cross-shell inner-quote escaping.

**D2 — The frozen 8-step scalar ladder (`call_arg`) lives in `crates/hand/src/cli.rs`.**
Each positional token `value: &str` is classified in exact order:
1. `"true"` | `"True"` -> `Ok(CallArg::Bool(true))`
2. `"false"` | `"False"` -> `Ok(CallArg::Bool(false))`
3. `"null"` | `"None"` -> `Ok(CallArg::Null)`
4. Starts with `"` (`value.starts_with('"')`): parsed with `serde_json::from_str::<String>(value)`. If it succeeds, `Ok(CallArg::Str(unescaped))`; if it fails (unterminated quote, invalid escape, or trailing characters after the closing quote such as `"a"b`), return `Err(...)` so `clap` exits `2` before any endpoint is resolved.
5. Unsigned hex prefix `0x` (`value.strip_prefix("0x")`): when the remainder is 1 to 16 ASCII hex digits and `u64::from_str_radix(hex, 16)` succeeds with a value `<= i64::MAX as u64`, `Ok(CallArg::Int(n as i64))`. Otherwise falls through to step 8 (`Str`).
6. JSON integer grammar without leading zeros (`0`, `-0`, or `-?[1-9][0-9]*`): when `value.parse::<i64>()` succeeds, `Ok(CallArg::Int(n))`. Leading-zero decimals (`007`, `05B8FFD649769855`), `+5`, `1_000`, and integers overflowing `i64` do not match and fall through to step 8 (`Str`).
7. JSON float grammar (`-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?` with at least a fractional or exponent part): when `serde_json::from_str::<f64>(value)` succeeds and `f.is_finite()`, `Ok(CallArg::Float(f))`. Partial dots (`.5`, `1.`), non-JSON floats (`nan`, `inf`, `-inf`), and overflowed exponents (`1e400`) fall through to step 8 (`Str`).
8. Fallback: `Ok(CallArg::Str(value.to_owned()))`.

Rejected: pure-string arguments (forces type-conversion boilerplate into every MCU script) and prefix tags like `s:100` or `int:100` (steals reachable bareword spellings such as URLs or locators).

**D3 — `CallArg` and `DeviceRunParams.args` in `crates/contracts/src/device.rs`.**
`CallArg` is defined in `hand-contracts`:
```rust
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CallArg {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}
```
With a custom `Deserialize` (or validation) ensuring only JSON `null`, `boolean`, `i64` integer, finite `f64` number, and `string` decode into `CallArg`, rejecting JSON arrays and objects with a clear serde error (`"a call argument must be a JSON scalar (null, boolean, number or string)"`).Because `f64` does not implement `Eq` due to `NaN` (which `CallArg` never holds), `CallArg` and `DeviceRunParams` implement `PartialEq` (and `Eq` via total finite-float comparison or keeping `PartialEq`).
`DeviceRunParams` adds:
```rust
#[serde(default, skip_serializing_if = "Vec::is_empty")]
pub args: Vec<CallArg>,
```
When `args` is empty, `serde_json::to_string(&DeviceRunParams)` emits the exact `{"device":...,"function":...,"cwd":...}` JSON it emits today. `LeaseSession::run` in `crates/hand/src/client.rs` passes `args: Vec::new()`.

**D4 — Old-daemon `invalid-request` on non-empty `args` maps to `ipc-unavailable`.**
An older daemon's `DeviceRunParams` has `#[serde(deny_unknown_fields)]` without `args`, so when a new CLI sends a non-empty `args` array, that daemon replies with `ErrorKind::InvalidRequest` (`invalid parameters for `device.run`: unknown field `args`...`). Because the CLI itself constructs valid `DeviceRunParams`, any `ErrorKind::InvalidRequest` returned for `device.run` when `!args.is_empty()` means the running daemon predates `args`. `call::run` maps that response to `ErrorKind::IpcUnavailable` with message `"the daemon at <endpoint> does not support arguments on `device.run`"` and the existing restart hint `"stop that daemon with `hand daemon stop`, so the next command starts this build's daemon"`.

**D5 — Deterministic Python literal and call expression rendering.**
`CallArg::render_python(&self) -> String` and `render_call_expression(function: &str, args: &[CallArg]) -> String` live in `hand-contracts` (and are called by `Framed::call_turn` in `crates/daemon/src/repl.rs`):
- `CallArg::Null` -> `"None"`
- `CallArg::Bool(true)` -> `"True"`, `CallArg::Bool(false)` -> `"False"`
- `CallArg::Int(n)` -> `n.to_string()`
- `CallArg::Float(f)` -> formatted via `serde_json::Number::from_f64(*f)` / `ryu` or standard formatting that guarantees a `.` or `e` (for example `1000.0` stays `1000.0`, `-0.25` stays `-0.25`, `-0.0` normalizes to `0.0` or `-0.0`)
- `CallArg::Str(s)` -> single-quoted `'...'` where:
  - `\` -> `\\`
  - `'` -> `\'`
  - `\n` -> `\n`, `\r` -> `\r`, `\t` -> `\t`
  - any other byte in `0x00..=0x1f` or `0x7f` -> `\x{:02x}`
  - all other valid UTF-8 characters are written verbatim.
- `render_call_expression(function, args)` produces `format!("{function}({})", ...)` — identical to `format!("{function}()")` when `args` is empty.
- `ReplBackend::call`, `ControlManager::call` and `server::device_run` take `args: &[CallArg]` (and `Turn::Call` holds `args: Vec<CallArg>`).

**D6 — Scripted REPL test double records full call expressions or arguments.**
In `crates/daemon/src/control.rs` and `crates/daemon/tests/serve_control.rs`, the test `ReplBackend` currently records `functions: Vec<String>`. To keep all existing zero-argument assertions (`repl.with(|state| state.functions.clone()) == ["step".to_owned()]`) intact without churn while testing parameterized calls, `ReplBackend::call` receives `function: &str` and `args: &[CallArg]` (or records `calls: Vec<String>` alongside `functions: Vec<String>`, where `calls` stores `render_call_expression(function, args)`).

## Risks / Trade-offs

- **[Risk] Windows PowerShell 5.1 strips inner double quotes in `'"007"'` before spawning `hand.exe`.** -> Mitigation: Without `kwargs`, the `"..."` escape hatch is only needed when passing a string that looks like a boolean, null, or number without leading zeros (`"true"`, `"100"`, `"1.2"`). `crates/hand/src/skill.md` documents the exact per-shell quoting table (`bash`/`zsh`, PowerShell 7.3+, Windows PowerShell 5.1 `"\"1.2\""`, and `cmd.exe` `"\"1.2\""`), and any half-mangled quote that still starts with `"` fails fast with exit status `2`.
- **[Risk] Future addition of `key=value` kwargs would reclassify barewords starting with `IDENT=`.** -> Mitigation: Documented as an explicit non-goal / deferral in the spec; if kwargs are ever introduced, they can use an explicit flag or be evaluated with full awareness of the scalar ladder.

## Migration Plan

- Single-build deployment as required by `README.md` ("The daemon and the `hand` CLI must be the same version and are deployed from the same build"). If an operator upgrades the binary while an older daemon is still running, zero-argument `hand call` continues to work unchanged and parameterized `hand call` fails as `ipc-unavailable` hinting `hand daemon stop`.
