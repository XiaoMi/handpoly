## Design

**D1 - The reset lives inside the framing's delivery turn, not beside it.** `Framed::call_turn`
(`crates/daemon/src/repl.rs:414`) and `Framed::delivery_turn` (`:405`) own the whole raw-mode turn:
`envelope` (`:380`) enters once and leaves once. A caller-driven `soft_reset()` on `ReplBackend`
would have to enter the raw mode again to reach it, so a delivery would cross two raw entries where
the rule says one, and `control.rs` - which decides the delivery from the digest - would start writing
frames. The framing keeps the frames; the caller keeps the decision.

**D2 - The order inside a delivery turn.** `Ctrl-A` and the raw prompt (`enter`, `:353`), then one
empty `Ctrl-D`, then the prompt the reset prints, then the script's bytes and `Ctrl-D` (`run_bytes`,
`:445`), then the call's exchange when there is one, then `Ctrl-B` and the friendly prompt (`leave`,
`:371`). Nothing is sent after the script's exchange on account of the reset: the reset belongs
exactly before the bytes it prepares the VM for.

**D3 - The handshake waits for the same prompt `enter` waits for.** The need is "the VM restarted", and
the firmware's restart is announced by the raw prompt that follows its banner. Matching the banner's
text would couple this repository to a sentence it does not own, so the wait is `RAW_PROMPT` (`:68`),
the single `>` byte, read through the same `read_until` the rest of the turn uses. The stream between
the two prompts is the firmware's own banner, which carries no earlier `>`, so the first prompt
consumed by `enter` cannot be mistaken for the reset's.

**D4 - Its bound is its own, and the budget measures execution.** `RESET_BOUND` is 1 s beside
`ENTER_BOUND` (`:38`) and `LEAVE_BOUND` (`:42`), and the 5 s budget still starts at the script's
first byte, so `CALL_BUDGET` keeps meaning "what the script and the call cost". The alternative -
charging the handshake to the budget - would report a silent board as `channel-client-too-slow`, and
the ruling is that a handshake that does not complete is an offline port. The worst case becomes
1 + 1 + 5 + 1 s, and the docs say so.

**D5 - A prompt that does not arrive is `ReplError::Offline`.** The same class `enter` already reports,
with a message naming the reset ("no raw REPL prompt after the soft reset within 1000 ms"). The
existing consequences follow unchanged: `run_turn` drops the handle and its digest and answers
`CallFailure::Offline`, so the command is `channel-offline` at exit 1; `warm_turn` drops them
silently; the board's session and control handle stay held and the next request opens a fresh REPL
handle and delivers again. No kind, member or hint is added, and no new failure path enters
`server.rs`.

**D6 - Exactly when.** One reset per delivery, and a delivery is exactly what the digest rule already
defines: `script.is_some()` in a call, and a warm-up whose bytes differ from the held digest or whose
handle holds none - the publish trigger included, so republishing the bytes a session already delivered
sends nothing, which is the case the publish requirement's digest clause now states. A scriptless call (`injected: false`) and an already-loaded warm-up send no
`Ctrl-D` at all, which is the same statement the code already makes by passing `None`. A fresh
handle's first delivery resets too, because a handle outlives neither an operator's manual REPL use nor
an earlier daemon's session.

**D7 - The digest rule is untouched.** Recorded only on an empty `stderr` inside the budget; cleared
before a changed script's attempt, on a dropped handle and on an ended session; kept by a raised call.
The reset adds no digest state: it happens before the bytes it is recorded for, so a reset that fails
records nothing because no delivery happened.

**D8 - The trait contract is stated, and the test double obeys it.** `ReplBackend::call`/`deliver`
docs (`:150-181`) say a delivery turn starts with the soft reset, because they are the contract a
scripted transport or a fake must satisfy. The integration fake (`FakeRepl`,
`crates/daemon/tests/serve_control.rs:346`) therefore counts the resets it is asked for: with the
digest decided in `control.rs`, that count is the only place where "one per delivery, none on a hit"
can be seen end to end, and where a reset failure can be injected to prove the handle is dropped while
the session survives.

**D9 - The spec is edited, not appended to.** The requirement at
`openspec/specs/product-plugin/spec.md:514` currently ends "SHALL send no soft reset before or after
the call" and carries the scenario *The board is not reset*; both are replaced by the frames the turn
now has, and the guarantee they expressed moves to a new requirement about turns that deliver nothing.
The budget requirement (`:537`) gains the exclusion, the warm-up's one-delivery requirement
(`:824`) gains the reset, and the publish requirement (`:773`) gains the digest clause that lets its
warm-up send nothing. Requirement bodies stay under 500 characters, with detail in scenarios.

**D10 - Documents move together.** `crates/daemon/src/repl.rs:1-28` (the module's "entering the raw mode
resets nothing"), `doc/design.md:119` and the four modified spec requirements are one statement spread
over several places; all of them change here, and `README.md` needs no edit because it describes the command's surface
and not the framing.

**D11 - What does not move.** The warming trigger set (sweep and `device.status`; `device.run` is the
delivery), `device.run`'s request and eight-member answer, selection, provisioning, the CLI's output
shapes and exit codes, one session and one serial queue per board, and every board-side rule. No
firmware change, no control-protocol method, no error kind.

## Risks

- **A soft reset may cost more than 1 s on this firmware**, which would turn every delivery into
  `channel-offline`. The real board measures it (task 4.2 (vi)); if it does not fit, the bound is the
  number that changes, not the handshake.
- **A reset could re-enumerate the CDC interface**, which would kill the handle mid-turn and surface as
  an offline port. The real-board run is the check: three calls on one session prove the handle
  survives two resets and a digest hit.
- **An early `>` in whatever the firmware prints after the reset** would let the wait return before
  the VM is up, and the script would race the reset. The unit test pins the byte order; the real board
  pins the firmware's actual banner. If a board ever prints a `>` before the prompt, the needle becomes
  the full banner - a change to D3, not to the rule.
- **Two resets where one is due** would throw away the state a digest hit exists to keep. The
  integration count (D8) and the counter scenario are the guard.
- **A delivery-free turn that resets by accident** cannot be seen through `injected`; only the reset
  count can. That is why D8 puts it in the fake rather than trusting `repl.rs`'s byte assertions alone.
