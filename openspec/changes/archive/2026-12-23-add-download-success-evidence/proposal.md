# Proposal — add-download-success-evidence

## Why

`hand download` decides a run's outcome from one number: the programmer's exit status. A
non-zero exit is `device-provision-failed`; exit `0` is reported as a successful flash and the
command exits `0`.

That rule is wrong for the programmers this product actually drives. `upgcmd`, the Allwinner
D13x download tool, exits `0` when the board never entered upgrade mode: it connects to no
device, writes nothing, prints `No uart device connected: g_uart_conn_state = 0`, and exits `0`.
The measured cost is real — a burn target was invoked after a reset that never reached the
bootloader, the command reported success, and nothing had been written to the board. The
operator's only defence today is to read `stdout` by hand and search it for the tool's own
success sentence. A tool that flashes firmware must not hand that judgement to a reader.

The asymmetry is what makes this urgent: a false *failure* costs a retry, but a false
*success* ships an unflashed board. Every other guarantee in the download path — the lease, the
render-once argv, the release on every path — is built on the premise that `exit_code: 0` means
the flash happened. It does not.

The smallest honest fix is to let the product author state the evidence, because the product
author is the only one who knows what their programmer prints: one optional member on the target,
and the run's outcome becomes the conjunction of the two facts the command already holds — the
exit status, and whether the captured output carries what a successful run prints.

## What changes

- A download target MAY declare `success`, an optional object. It carries at least one of
  `stdout` and `stderr`, each a non-empty string the target's declared stream must contain
  verbatim for the run to count as a success. A target that declares neither member fails as
  `config-invalid`; a target that omits `success` keeps today's exit-status-only rule exactly.
- `success` is judged after the programmer exits, on the streams `hand download` already
  captures for its report. Nothing new is read, no second process runs, and no stream is
  re-read: the capture that fills `stdout`/`stderr` in the report is the same capture the
  evidence is matched against.
- A run whose programmer exits `0` but whose declared stream does not carry its evidence
  fails as `device-provision-failed` — the existing kind, because the flash the command was
  asked to perform did not happen. Its message names the target, the stream and the text that
  was sought, and carries the kept last 2000 bytes of each non-empty stream so the operator sees
  what the tool actually said. The post-hook SHALL NOT run.
- Evidence is matched in the **tail** of the named stream — its last 1 KiB — not anywhere in the
  retained capture. The rule the command enforces is "the tool finished saying this", not "the
  tool once said this": a tool that prints its success sentence and then goes on printing
  progress or errors has moved that sentence out of the tail and does not count as successful.
  Matching is a plain byte-substring test, case-sensitive, against the captured bytes. No regular
  expression, no glob, no case folding, no newline normalization.
- The `success` object is part of the validated document, so every document consumer inherits
  the rule: `hand plugin check` and `hand device setup` refuse a malformed `success` object with
  the target's name in the message, and the value travels to the CLI alongside the target it
  belongs to, through the `channel.lend` answer that already carries the selected target.
- `hand plugin check`'s own object members do not change: the check validates `success` and says
  nothing about it, exactly as it validates a hook without resolving it.

Not added, deliberately: no `exit_codes` member (the exit status rule is unchanged and a target
that needs a non-zero success code is not a case anyone has measured); no per-stream "must not
contain" member, no regular expressions, no timeouts, no retry, no verification by reading the
board back after the flash, no change to any other command, and no new error kind. One failure
shape stays out of scope by decision: a programmer that prints its success sentence and then
exits `0` having printed nothing further still counts as a success, because the sentence is
inside the tail. Closing it needs a board read-back after the flash, which 30 MB of NOR over UART
makes impractical, and the shape needs a tool that both prints its verdict early and reports a
failure with a silent exit `0`. Noted here so the limit is on the record, not to be solved here.

## Normal path and operator experience

The D13x bench, unchanged document:

```json
{"name": "burn", "channel": "serial:3",
 "command": ["upgcmd", "-u", "{port}", "-b", "1000000", "-p", "image", "{image}"]}
```

becomes:

```json
{"name": "burn", "channel": "serial:3",
 "command": ["upgcmd", "-u", "{port}", "-b", "1000000", "-p", "image", "{image}"],
 "success": {"stdout": "successfully!"}}
```

- A burn that worked: the programmer exits `0` and prints
  `Burn … successfully!`; the command reports success exactly as today. The report's shape is
  unchanged — eleven members, no new one.
- A burn that did not: `upgcmd` exits `0` and prints `No uart device connected: …`; the command
  now fails `device-provision-failed`, naming `burn`, `stdout` and `successfully!`, with the
  tool's output in the message. The lease is released exactly once, and the post-hook does not
  run.
- A target with no `success`: behaviour is byte-for-byte what it is today.

## Impact

- `host/crates/contracts/src/document.rs`: `Target` gains `success: Option<SuccessEvidence>`
  with `skip_serializing_if`, plus the `SuccessEvidence` type carrying `stdout` and `stderr` as
  `Option<String>`. The member travels inside `LendDocument::download`, which already crosses
  IPC, so no method, payload wrapper or protocol version changes.
- `host/crates/daemon/src/plugin.rs`: `TargetFile` gains the member, `check_download_target`
  judges it, and a malformed object fails through the existing `invalid(...)` path naming the
  target. The module doc's list of ignored members drops `success` from "unknown".
- `host/crates/hand/src/download.rs`: `run_child` gains the evidence check for the exit-`0`
  path, and `execute` gains one branch so a failed evidence check reports the same
  `device-provision-failed` shape a non-zero exit does while skipping the post-hook.
- Tests: unit cases in `plugin.rs` for the document rule, unit cases in `download.rs` for the
  match and the miss (both streams, both directions), one integration case driving a fake
  programmer that exits `0` with and without the declared text. `tests/download.rs`'s existing
  fixtures already script an exit status and output, so the new cases reuse them.
- Docs: `host/crates/hand/src/skill.md`'s download section gains the member and the false-success
  warning; `doc/design.md`'s download paragraph gains the rule.
- Firmware, fixtures and other commands: no change.

## Risks and what this deliberately does not fix

- A wrong `success` string turns a working flash into a reported failure. This is the safe
  direction of the error and is why the message quotes the tool's actual output: the operator
  sees what was printed and what was sought, in one place. The spec names it explicitly.
- The rule is only as good as the product author's choice of text. A string so generic that it
  appears in an error message defeats it. The manual states that the evidence should be the
  tool's own success sentence, not a word like `OK`.
- A daemon older than this change silently drops the member: `Target`'s other optional members
  already carry `skip_serializing_if`, and a `success` the old daemon never decoded is not in
  the answer it sends. The CLI then sees a target with no evidence and applies the exit-status
  rule — a false success, invisibly. The CLI cannot detect this: a target that declared no
  `success` and a target whose `success` an old daemon stripped reach it as the same value, so
  no refusal is possible on that side (design D5). Every command that needs a daemon spawns it
  from its own executable (`current_exe()`), so a fresh start is always this build's daemon; a
  stale daemon means the binary was replaced under a running daemon — building in place over the
  installed path, or copying a new binary over it — and no sanctioned restart-on-replace route
  exists (`hand update` was removed). Recorded as a known limitation, with the recovery being
  `hand daemon stop`.
- Unverified until a board run records it: that `upgcmd` prints `Burn … successfully!` on the
  D13x bench and `No uart device connected: …` when it fails. Both sentences were observed by
  hand on 2026-12-10; the automated suite drives a fake programmer, so the real string stays a
  claim until the change is applied to the bench document and used for one flash.

## Capabilities

### Modified Capabilities

- `product-plugin`: the download target gains an optional `success` evidence object, and the
  programmer-outcome requirement stops making the exit status the only fact that decides a run.

## Rulings this change carries

- **R1 — the evidence is the product's, not the bench's.** The string lives in the document
  beside `command`, for the same reason `command` does: only the product author knows which
  programmer runs and what it prints. A bench-level or CLI-level flag would split one run's
  definition across two files.
- **R2 — no new error kind.** A run without its evidence is the same event as a non-zero exit:
  the flash did not happen. `device-provision-failed` already means exactly that, and its
  message is the place the two causes are told apart.
- **R3 — substring, not pattern.** The repository carries no regex dependency, and adding one to
  match a literal sentence is a poor trade; a product author who needs structure can declare the
  distinctive part of the sentence. Recorded so a later request for patterns is a change of
  ruling, not a bug report.
