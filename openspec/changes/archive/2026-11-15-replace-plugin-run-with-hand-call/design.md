# Design — `replace-plugin-run-with-hand-call`

## Context

`hand plugin run` sends the script's bytes between `Ctrl-A` and `Ctrl-D` on every invocation and
reports the one reply. The daemon already holds a board's REPL handle for the session's life
(`crates/daemon/src/control.rs`, `HeldRepl`), so the port stays open between commands — but nothing
records *what* was delivered to it, and each turn re-executes the whole module. MicroPython's raw
REPL does not reset the VM when it changes mode: a `Ctrl-D` at the friendly prompt is a soft reset,
while the `Ctrl-D` this path writes only terminates the code it pasted, and no soft reset is sent
before or after a call. A script delivered once therefore stays defined and its globals survive. This change relies on exactly that:
the daemon skips the delivery when the bytes are unchanged, then calls one function.

## Decisions

**D1. The command is replaced, not aliased.** `hand call <FUNCTION> --device <HW_ID> [--json]` is a
top-level subcommand beside `daemon`, `device`, `channel` and `plugin`. `PluginCommand::Run` is
deleted with no alias, deprecation window or shim, as `device provision` was: a second spelling would
have to answer which name the report belongs to. `hand plugin` keeps `check` and `info`.

**D2. `<FUNCTION>` is screened by shape only.** The value parser accepts
`[A-Za-z_][A-Za-z0-9_]*` and rejects everything else, so a malformed name fails like a malformed
hardware ID: exit 2, no daemon, no port. Python keywords are *not* screened on the host — a keyword is
shape-valid, and a keyword table would be a Python-version claim this repository does not otherwise
make. `for()` reaches the board, whose `SyntaxError` fails the call as `config-invalid`. A name that is
not an identifier could never be sent safely, which is why that half is the parser's job.

**D3. The digest identifies the bytes that were injected.** `HeldRepl` gains
`loaded: Option<ScriptDigest>`, a `u64` from `std::collections::hash_map::DefaultHasher` over the exact
bytes handed to the REPL (local script or board-copy section, they are the same relation). It is
compared only inside one daemon process, never written to disk, and never re-verified against the
board. It is cleared when the bytes to deliver differ (a changed script), and dropped with the
handle when that handle is dropped (an exchange that lost its delimiters), when the session is
forgotten, and when the daemon stops, because in each case the port it describes is gone. The worker
loop owns the handle, so the digest is stored beside it and can never outlive that handle.

**D4. A call records the digest when the delivery succeeded, and only then.** The turn sends the
script, reads its reply, and only when that reply arrived inside the budget with an empty stderr does
it record the digest and send `<FUNCTION>()`. An injection that raised, timed out or lost its
delimiters records no digest, so the next call delivers the script again instead of calling into a
half-defined module. A delivery that succeeded is recorded even when the call after it then expires,
so the REPL reports its delivery outcome on an expiry rather than only a bare timeout - otherwise an
expensive call would silently cost the board its state on the next command. Because a changed script
clears the previous digest before its delivery is attempted, a failed delivery of new bytes can never
leave the digest of older ones behind.

**D5. Two exchanges, one budget, and only the call's output is reported.** A turn that needs the
script runs two raw-REPL exchanges inside one `Ctrl-A`/`Ctrl-B` pair: script, then `<FUNCTION>()`. The
5 s budget spans from the first byte written (the script's first byte, or the call's when nothing is
injected) to the final delimiter of the last reply; entering and leaving the raw mode keep their 1 s
bounds. The report carries the *call's* `stdout` and the call's stderr, so a caller sees the same
answer whether or not the script had to travel; the script's own import-time output is not reported.
An injection that prints but succeeds therefore prints nothing through `hand call` — the alternative,
merging both captures, would make the first call after an edit answer differently from the second for
no reason the caller can see.

**D6. A raise never costs the board its state.** A raised call — `NameError` for an undefined name,
`TypeError` for a non-callable, an exception inside the function — keeps the REPL handle *and* the
digest, so the next call retries the call without reloading. Dropping the handle on `NameError` would
punish a typo with a top-level re-execution and a state reset, which is the exact loss this change
exists to prevent. Only a changed script, a dropped handle or an ended session clear the digest.

**D7. A failure says what raised.** `RunFailure::Raised` carries whether the injection or the call
raised, because the message names a file in one case and a function in the other: "the script
`/path/actions.py` on board `X` raised: …" against "the function `step` on board `X` raised: …". The
kind is `config-invalid` in both cases, as before; no new kind is introduced.

**D8. The report grows by two members.** With `--json` exactly `hw_id`, `function`, `source`,
`document`, `script`, `stdout`, `truncated`, `injected`; text mode prints the same eight as
`name: value` lines, `injected` always as `true`/`false`, with the capture after `stdout:`. `injected`
is the only visible evidence that the VM state was kept (D5 makes the capture identical either way),
and folding it into `source` would overload a member that means where the bytes came from.

**D9. The IPC method keeps its name and gains a member.** `device.run` stays `device.run`,
`DeviceRunParams` gains `function`, `DeviceRunResult` gains `function` and `injected`. Renaming the
method to `device.call` would touch the daemon's table and every test for no behavioural gain, and the
`fold-provision` precedent kept `device.provision` for the same reason.

**D10. The REPL boundary takes the script as an option.** `ReplBackend::execute(script, budget)`
becomes `call(script: Option<&[u8]>, function: &str, budget)`: `None` means "already loaded, just
call". The framing owns the ordering, the one budget, the two delimiter splits and the `Ctrl-C`
drain; the caller decides whether a script is due from its digest. This keeps the digest out of the
port layer and the framing out of the session layer.

**D11. Internal names follow the command.** `RunScript` → `CallScript`, `RunOutput` → `CallOutput`,
`RunFailure` → `CallFailure`, `RunSource` → `CallSource`, `Turn::Run` → `Turn::Call`, and
`crates/hand/src/plugin_run.rs` → `crates/hand/src/call.rs`. The wire names of D9 are deliberately
not renamed. Acceptance tolerates no half-renamed path: the CLI, the daemon, the tests and the docs
either say call or do not mention the command at all.

**D12. Language and messages.** The help text calls one function the board's plugin script defines;
failures read "cannot call `<FN>` on board `<HW>`: …", and the injection side keeps naming the script
path. `hand device setup`'s hint for an absent package is unchanged, because publishing is still the
next step.

## Risks

- **The VM assumption.** Everything rests on raw REPL `Ctrl-A`/`Ctrl-B` preserving the MicroPython
  namespace. It is verified on hardware before Gate 3 with a script that counts across calls; if it
  ever failed, the second call would raise `NameError` instead of printing `2`, and D6's "keep on
  raise" would turn that into a repeated `config-invalid`, which the acceptance is written to notice.
- **Import side effects happen once per session.** A script that arms hardware at import time is now
  armed once per daemon session, not once per command. That is the point of the change, and D5's
  "only the call's output" keeps the report honest about what was executed on this turn.
- **A digest collision** would skip a needed injection. A 64-bit SipHash over script-sized inputs is
  not a practical risk, and the alternative (byte comparison) would keep a copy of the script in the
  session for no gain.
