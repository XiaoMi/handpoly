## Why

A delivery executes the new script's bytes inside the VM that holds whatever ran before. The digest
keeps that state on purpose when the bytes are identical, but when they change the new script lands on
the old globals: a name the new script no longer defines still answers, and the modules and heap the
old one loaded stay live. The board's REPL is also reachable by an operator, so a session can inherit
a VM someone else left dirty. Today the delivery path says the opposite in three places -
`crates/daemon/src/repl.rs:18-22`, `doc/design.md:119` and the product-plugin requirement at
`openspec/specs/product-plugin/spec.md:514-536` state that entering the raw mode resets nothing and
that no soft reset is sent before or after a call - so the ruling this change records is a reversal,
not an addition: a delivery must meet a VM that holds nothing from an earlier script, and a turn that
delivers nothing must still meet the VM its predecessor built.

## What Changes

- Inside the existing raw-REPL turn, and only when that turn delivers a script, the daemon first sends
  an empty `Ctrl-D` and waits for the raw prompt the firmware prints after its soft reset, then sends
  the script and `Ctrl-D` exactly as today. A warm-up's delivery takes the same step; a call whose
  bytes match the held digest (`injected: false`) and a warm-up whose bytes are already loaded send
  nothing at all, so the VM's state survives between those turns.
- The handshake is bounded by its own 1 s, outside the 5 s exchange budget, and a prompt that does not
  arrive is a lost REPL port: the handle and its digest are dropped, the board's session and its
  control handle stay held, a call fails `channel-offline`, and a warm-up stays silent. No new error
  kind, no new board protocol method, no new answer member, no firmware change.
- The digest rule, `injected`, the 5 s budget, the 1 s bounds entering and leaving the raw mode, one
  session and one serial queue per board, the warming trigger set, non-invocation of the function
  screen (`hand call`)'s selection, stdin/stdout separation, and both output shapes are unchanged.
- The spec's current prohibition becomes a requirement: the product-plugin requirement that forbids a
  soft reset is rewritten, the budget requirement records that the handshake is outside it, and two
  requirements are added - a delivery-free turn resets nothing, and the handshake's bound and its
  failure are the port's.
- `crates/daemon/src/repl.rs`'s module doc, `doc/design.md`'s call and budget paragraphs, and the
  `ReplBackend` trait's delivery contract move with the rule; the integration suite's fake REPL learns
  to count the resets it is asked for, so "one reset per delivery, none for a digest hit" is asserted
  where the digest decides.

## Impact

- Affected: `crates/daemon/src/repl.rs` (framing step, its constant, docs, scripted unit tests),
  `crates/daemon/tests/serve_control.rs` (the fake REPL's reset count and the assertions on it),
  `crates/daemon/src/control.rs` (the delivery contract in `run_turn`'s and `warm_turn`'s docs, and the
  unit-test double's reset count);
  `doc/design.md`, and this change's `product-plugin` delta.
- Unchanged: `crates/contracts`, `crates/hand` (CLI and `call.rs`), `crates/control-link`,
  `crates/daemon/src/{plugin.rs,server.rs,channel/*}`, `openspec/specs/{ipc-protocol,device-management,control-link,daemon-lifecycle}`,
  `openspec/fixtures`, and `hand-fw`.
- Cost: every delivery pays one soft reset, measured on the real board and recorded against the 1 s
  bound; a turn that delivers now bounds at about 8 s in the worst case (1 s entering, 1 s for the
  handshake, 5 s of exchanges, 1 s leaving) instead of 7 s. A call that delivers nothing pays nothing.
- Out of scope: resetting on a digest hit, a per-function or per-script opt-out, and any board-side
  rule - what the firmware does during the reset and what it prints stay `hand-fw`'s.
