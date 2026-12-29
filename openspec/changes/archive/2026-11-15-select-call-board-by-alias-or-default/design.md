## Context

`hand call` reaches a board through the daemon: `crates/hand/src/cli.rs` screens `--device` with
`hardware_id_arg` (exactly 16 uppercase hex, exit 2) and `crates/hand/src/call.rs` sends one
`device.run`. In the daemon, `device_run` (`crates/daemon/src/server.rs:1624`) looks its `hw_id` up in
the bench's `ports` and `repl_ports` and never resolves anything else, while `device_status`
(`:1326-1400`) already resolves a selector - configured `alias` first, enumerated `hw_id` second, else
`channel-not-found` with the hint "name a configured alias or a 16-digit hw_id". The bench
(`crates/daemon/src/control.rs:202`) carries `identities` (configured DUTs), `ports` (board `hw_id` to
control-port name) and `repl_ports`. Alias rules and alias/`hw_id` uniqueness belong to
`crates/daemon/src/identity.rs`.

## Decisions

**D1 - The daemon resolves, in the request that calls.** `device.run` carries what the operator typed
and the daemon resolves it in the bench read it already performs. The CLI resolves nothing, so the
selection rule exists once, configuration stays inside the process that owns it, and no window opens
between a client's lookup and its call. Rejected: a CLI lookup through `device.list`/`device.status`
(second round trip, duplicated rule, and a board that appears between the two requests).

**D2 - Candidates are boards with a control port.** The default names the board when exactly one
`hw_id` appears in the bench's `ports`. A configured identity whose board is absent cannot be called,
so it neither counts nor creates ambiguity; an unconfigured board that enumerates is selectable and its
script comes from the board's package, exactly as an `hw_id` selector would. The candidate set is the
same set `device list` reports as online.

**D3 - One selector rule, the same as `device.status`'s.** A selector matches a configured `alias` first,
then an enumerated `hw_id`. Alias first is the existing rule and the only one consistent with the
identity loader, which refuses a duplicate alias but cannot forbid an alias that spells another board's
`hw_id`. The call's rule is implemented once, as `Bench::select`; `device.status` keeps its own selection
code from before this change, which agrees on the alias-before-`hw_id` order and diverges only where it
must - it reports a configured board whose board is absent as offline instead of refusing it. Converging
the two is left out of this change and listed under Risks.

A selector that matches neither is `channel-not-found` naming the selector, with the hint that names
both spellings and `hand device list`. An alias that resolves to a board with no control port is
`channel-not-found` too, naming the board as well as the alias, because the alias is configured and the
board is simply not attached - the case `device status` reports as offline instead of refusing.

**D4 - The two default failures keep kinds that already exist.** No control port enumerates:
`channel-not-found`, message "no board enumerates a control port", hint naming `--device` and
`hand device list`. More than one enumerates: `channel-attribution-ambiguous`, naming each candidate by
its `dut` (the alias when a file claims it, else the `hw_id`) and hinting that `--device` names one.
The kind is reused deliberately: the bench cannot attribute the request to one board, which is what an
attribution ambiguity is, and adding a seventeenth kind would be a wire change for a selection failure.

**D5 - The answer keeps eight members.** `dut` is resolved for messages only - the ambiguity sentence
names candidates - and the answer still identifies the board by its resolved `hw_id`. The text block
and `--json` therefore do not change, and a caller that ignores aliases still reads what it read before.

**D6 - `device.run` params become `{device?, function}` and refuse unknown members.**
`DeviceRunParams { device: Option<String>, function: String }`, `device` omitted when absent,
`deny_unknown_fields` on the struct. Without the refusal a pre-change client's `{hw_id, function}` would
deserialize with `device: None` and silently call the bench's only board - the worst failure mode this
change can create. With it, that client is answered `invalid-request`. The reverse direction is safe: an
old daemon ignores `device` and then misses its required `hw_id`, so it refuses the request instead of
guessing.

**D7 - The CLI screens for emptiness only.** `board_selector_arg` rejects an empty `--device` (exit 2)
and forwards every other spelling, including one that looks like a malformed hardware ID, because a
legal alias may be spelled like one. Alias shape (non-empty, no whitespace) stays in the identity
loader, where a violation is already `config-invalid`. The known cost, accepted: `--device 05b8ffd6...`
(lowercase) changes from an exit-2 parser rejection to an exit-1 `channel-not-found` - resolution
cannot distinguish it from an alias that happens to contain lowercase hex.

**D8 - Resolution sits outside every budget and outside warming.** The bench read and the selection
happen before `Control::call` enqueues the turn, so the turn still gets its full 5 s from its own first
byte and a call queued behind another request is unaffected. Resolution reads the bench exactly as
`device.status` does and calls nothing on the board: the warming trigger set stays the sweep and
`device.status`, and `device.run` stays the delivery.

**D9 - Failures keep the shapes the CLI forwards.** Every failure is a `DiscoveryError` with an existing
kind, the message naming the selector or the bench, and a hint naming the command step that resolves it
(`--device <alias or hw_id>`, `hand device list`). stdout stays empty; the CLI forwards the payload and
exits 1.

**D10 - Scope is `hand call`.** `device setup --device` and `plugin info --device` keep requiring a
16-hex hardware ID and their hints stay true; the board control protocol, firmware, the REPL handle, the
digest and the log gain nothing.

**D11 - Evidence.** Daemon unit cases for the resolver over a scripted bench (alias, `hw_id`, alias
beating an `hw_id`, absent selector with one candidate, zero, several, alias to an absent board,
unknown selector); contract cases for the params shape (absent member, present member, unknown `hw_id`
refused); `serve_control` cases proving the end-to-end shapes; CLI cases proving the request body and
the empty-selector rejection; and four real-board cases on `05B8FFD649769855` - by `hw_id`, by alias,
with no `--device`, and a typo'd alias refused as `channel-not-found` naming it. Multi-board and
no-board stay in `serve_control`, because this host has one board and unplugging needs root.

**D12 - Documentation moves with the rule.** `README.md`'s call entry and `doc/design.md`'s call
paragraph state the selector's two spellings, the default, and that resolution is a bench read that
neither warms nor consumes a budget.

## Risks

- **Silence about the wrong board.** A default that picks a board the operator did not mean is a call
  that runs somewhere harmless-looking. Mitigated by D2 (only enumerated boards count) and by the
  answer naming the resolved `hw_id`; the ambiguity failure lists every candidate rather than guessing.
- **Wire compatibility.** D6 is the whole mitigation; without `deny_unknown_fields` a stale client would
  silently call the default board. The protocol version stays 1 because the versioned surface - method
  name, answer members, error payload - is unchanged, and both directions refuse rather than misfire.
- **A bench that changes between the read and the turn.** Resolution uses one bench snapshot, the same
  one `device.status` uses; a board that disappears afterwards fails the turn exactly as it does today.
- **Two copies of the selector order.** `Bench::select` and `device_status`'s inline selection agree
  today; nothing but a later change keeps them agreeing. The delta spec constrains only the call, so the
  duplication is a maintenance risk rather than a spec gap.
- **Alias/`hw_id` collision.** D3 keeps the existing precedence; a bench that spelled an alias as
  another board's `hw_id` is refused by the identity loader only when two files claim one value, so the
  ambiguity is resolved by rule, not by refusal.
