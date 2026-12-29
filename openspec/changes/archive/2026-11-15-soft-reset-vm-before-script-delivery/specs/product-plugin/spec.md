## MODIFIED Requirements

### Requirement: The raw REPL delivers the script when it is due and splits each reply

The daemon SHALL enter the board's raw REPL once per call. When a delivery is due it SHALL first send
one empty `Ctrl-D` and wait for the raw prompt the reset prints, then send the script and `Ctrl-D`.
It SHALL then send `<FUNCTION>()` and split each reply `OK<stdout>\x04<stderr>\x04` at its delimiters,
so what printed and what raised stay apart and attributed to the delivery or the call. It SHALL leave
the REPL at its friendly prompt afterwards.

#### Scenario: stdout and stderr stay apart

- **WHEN** a function prints `before` and then raises
- **THEN** `stdout` carries `before` and stderr carries the traceback, and neither contains the other

#### Scenario: The delivery's traceback is the script's

- **WHEN** the script raises while it is being delivered
- **THEN** the failure names the script and never the function, and no `<FUNCTION>()` expression is sent

#### Scenario: The board is not reset

- **WHEN** a call delivers no script because the held digest matches its bytes
- **THEN** no empty `Ctrl-D` is sent, so objects the board held before the call are still there

#### Scenario: The reset precedes the script

- **WHEN** a call delivers a script
- **THEN** the bytes written are `Ctrl-A`, the empty `Ctrl-D` the reset needs, the script's bytes and `Ctrl-D`, the call expression and `Ctrl-D`, in that order

### Requirement: A call's exchanges share one fixed budget

The delivery's and the call's exchanges SHALL share one 5 s budget, from the script's first byte - or the call's, when no delivery is due - to the last half of the final reply; the
soft reset's handshake SHALL be outside it. On expiry the daemon SHALL interrupt with `Ctrl-C`, drain
within a fixed 1 s grace, and fail the command as `channel-client-too-slow` naming the budget, whatever
the drained reply holds. No flag SHALL change the budget and no client-side deadline SHALL exist.

#### Scenario: A script that never returns

- **WHEN** a function loops forever and is interrupted, so its stderr carries a `KeyboardInterrupt` traceback
- **THEN** the command fails as `channel-client-too-slow`, not as `config-invalid`, and the port stays held by the daemon

#### Scenario: A delivery that never finishes

- **WHEN** the script loops while it is being delivered, so the call's expression is never sent
- **THEN** the command fails as `channel-client-too-slow` and no digest is recorded for that script

#### Scenario: A client clock does not decide

- **WHEN** a call is queued behind a long provision and then executes within its budget
- **THEN** the command waits for the whole queue and fails only if its exchanges outlive their 5 s

#### Scenario: The handshake does not spend the budget

- **WHEN** the soft reset's prompt arrives after most of its own 1 s bound
- **THEN** the delivery and the call still get their whole 5 s and the call succeeds

### Requirement: A delivery without a call is one delivery

A warm-up whose delivery is due SHALL send only the script: one raw-REPL turn framed like a call's
delivery, the soft reset included, under the 5 s budget the exchanges share and the 1 s bounds entering,
resetting and leaving, with the reply's output discarded. Its digest SHALL follow the call's rule:
recorded only when the reply arrived inside the budget with an empty stderr.

#### Scenario: The warm exchange sends the script alone

- **WHEN** a warm-up's delivery is due
- **THEN** the board receives the reset's empty `Ctrl-D` and then the script between `Ctrl-A` and `Ctrl-D`, and no `<FUNCTION>()`

#### Scenario: A warm delivery's output is discarded

- **WHEN** the warmed script prints while it is being delivered
- **THEN** no output is reported anywhere, and the next call's answer carries only what its function printed

#### Scenario: A warm delivery that raises records nothing

- **WHEN** the warmed script raises
- **THEN** no digest is recorded, and the next call delivers the script again and reports the raise

### Requirement: A publish warms the board it wrote

After a `device.provision` whose write, read-back and comparison agreed, the daemon SHALL enqueue one
warm-up for that board, carrying the script section of the compared bytes, when the same enumeration
reported its MicroPython REPL port. The warm-up SHALL be enqueued before the provision answer is
written, and the answer SHALL NOT wait for it. It SHALL deliver those bytes without reading the board
back or the host's configuration, and send nothing when the held digest matches them.

#### Scenario: A setup warms the bytes it published

- **WHEN** `hand device setup` publishes to a board that enumerates its REPL port, and the package's script section differs from what the session last delivered
- **THEN** that section is delivered without a read-back, and the next call reports `injected: false`

#### Scenario: The answer does not wait

- **WHEN** a publish enqueues its warm-up
- **THEN** the provision answer carries its confirmed size without waiting for that warm-up

#### Scenario: A publish to a board with no REPL interface warms nothing

- **WHEN** the board enumerates its control port and no interface 0
- **THEN** the provision answers with its size and no warm-up is enqueued

#### Scenario: A publish matching the held digest sends nothing

- **WHEN** the published script section is byte-identical to what the session's last delivery recorded
- **THEN** no reset and no script are sent, and the VM state the earlier delivery built survives

## ADDED Requirements

### Requirement: A turn that delivers nothing resets nothing

A turn that delivers no script SHALL send no soft reset, so the VM keeps the globals, functions and
heap the delivery before it built: a call whose script bytes match the held digest, and a warm-up whose
bytes match it, both leave the board alone. A changed script SHALL still reach a VM that holds nothing
from the script before it.

#### Scenario: A digest hit sends no reset

- **WHEN** the script is unchanged and a call reports `injected: false`
- **THEN** no empty `Ctrl-D` preceded that call, and a counter the script defines continues from its last value

#### Scenario: A warmed board's first call resets nothing

- **WHEN** a warm-up delivered these exact bytes and a call follows it
- **THEN** the answer reports `injected: false` and no reset precedes the call

#### Scenario: A changed script meets a VM that holds nothing

- **WHEN** the new script keeps a function that calls a name the previous script defined and this one does not, and the new bytes are delivered
- **THEN** that name is gone, so calling the function raises `NameError` rather than reaching the old definition

### Requirement: The soft reset is bounded and its failure belongs to the port

The soft reset's handshake - the empty `Ctrl-D` and the raw prompt it answers with - SHALL be bounded
by 1 s, outside the 5 s budget. A prompt that does not arrive in time SHALL be a lost REPL port: the
handle and its digest are dropped, the board's session stays held, a call fails as `channel-offline`,
and a warm-up reports nothing.

#### Scenario: A reset that never answers is an offline port

- **WHEN** the empty `Ctrl-D` is written and no raw prompt follows within 1 s
- **THEN** the call fails as `channel-offline`, the REPL handle and its digest are dropped, and the session's control port stays held

#### Scenario: A warm-up's lost reset is silent

- **WHEN** a warm-up's handshake answers no prompt within its bound
- **THEN** no answer changes, the REPL handle and its digest are dropped, and the session survives for the next request
