## Why

`hand plugin run` executes a board's plugin script from the top on every invocation, so nothing the
script set up survives the command: a bench that wants to exercise one action re-runs the whole module
each time, and any state the script built (handles, calibration, counters) is thrown away. The board's
REPL can hold that state - what was missing is a command that names *one function* and a daemon that
does not reload a script it already delivered.

## What Changes

- `hand call <FUNCTION> --device <HW_ID> [--json]` replaces `hand plugin run`. `<FUNCTION>` is a
  Python identifier the argument parser validates; the command calls that function on the board's
  MicroPython REPL.
- The daemon keeps, with the board's REPL handle, the digest of the script bytes it last injected
  successfully. A call whose bytes match that digest skips the injection and calls the function
  directly, so the board's VM state survives between commands; a first call, a changed script, a
  dropped REPL handle or a new session injects the script first.
- A call is one turn with at most two raw-REPL exchanges under one 5 s budget: the script when it is
  due, then `<FUNCTION>()`. The reply is split at its delimiters as before, so a raised script, a
  raised function, an undefined name and a non-callable name all stay `config-invalid` with the
  traceback and an empty stdout.
- The reported facts gain `function` and `injected`, and the `device.run` request gains `function`;
  no board control-protocol method, no error kind and no firmware change.
- `hand plugin run` disappears from the CLI, the specs and the tests; `hand plugin` keeps `check`
  and `info`.

## Impact

- Affected code:
  - `crates/contracts/src/device.rs`: `DeviceRunParams` gains `function`; `DeviceRunResult` gains
    `function` and `injected`. `crates/contracts/src/lib.rs` keeps `METHOD_DEVICE_RUN`'s name and its
    re-exports.
  - `crates/daemon/src/repl.rs`: the raw-REPL framing runs up to two exchanges per turn under one
    budget.
  - `crates/daemon/src/control.rs`: the run turn becomes a call turn, `HeldRepl` carries the loaded
    script's digest, and a failure says whether what raised was the script or the function.
  - `crates/daemon/src/server.rs`: `device.run` takes and answers the function.
  - `crates/daemon/tests/serve_control.rs`: the `device.run` suite follows the request and answer,
    plus the injection bookkeeping cases.
  - `crates/hand/src/cli.rs`, `crates/hand/src/lib.rs`, `crates/hand/src/output.rs`: the `call`
    subcommand, its dispatch and its eight-fact renderer; `crates/hand/src/plugin_run.rs` becomes
    `crates/hand/src/call.rs`.
  - `crates/hand/tests/plugin_run.rs` becomes `crates/hand/tests/call.rs`; `cli_shape.rs` and
    `output_modes.rs` follow the new surface.
  - `README.md`, `doc/design.md`.
- Specs: `product-plugin` (the run family becomes the call family, two requirements added),
  `ipc-protocol` (`device.run`'s request and answer), `device-management` (the REPL session wording).
- Unchanged: the board protocol, the sixteen error kinds, `hand-fw`, the script-source and fallback
  rules, `--device` selection, the control-session design, `openspec/fixtures/plugin-package/`.
