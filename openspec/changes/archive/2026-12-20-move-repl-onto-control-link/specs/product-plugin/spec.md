# Spec Delta

## MODIFIED Requirements


### Requirement: A call's exchanges share one fixed budget

The delivery's and the call's exchanges SHALL share one 5 s budget, from the script's first byte - or the call's, when no delivery is due - to the last half of the final reply; the
soft reset's handshake SHALL be outside it. On expiry the daemon SHALL interrupt with `Ctrl-C`, drain
within a fixed 1 s grace, and fail the command as `channel-client-too-slow` naming the budget, whatever
the drained reply holds. No flag SHALL change the budget and no client-side deadline SHALL exist.

#### Scenario: A script that never returns

- **WHEN** a function loops forever and is interrupted, so its stderr carries a `KeyboardInterrupt` traceback
- **THEN** the command fails as `channel-client-too-slow`, not as `config-invalid`, and the board's session and REPL state stay held by the daemon

#### Scenario: A delivery that never finishes

- **WHEN** the script loops while it is being delivered, so the call's expression is never sent
- **THEN** the command fails as `channel-client-too-slow` and no digest is recorded for that script

#### Scenario: A client clock does not decide

- **WHEN** a call is queued behind a long provision and then executes within its budget
- **THEN** the command waits for the whole queue and fails only if its exchanges outlive their 5 s

#### Scenario: The handshake does not spend the budget

- **WHEN** the soft reset's prompt arrives after most of its own 1 s bound
- **THEN** the delivery and the call still get their whole 5 s and the call succeeds

### Requirement: Reaching and leaving the raw mode is bounded

Entering the raw mode and leaving it SHALL each be bounded by 1 s, independently of the 5 s budget the
exchanges share; the raw mode SHALL be entered once per call. A raw prompt that does not arrive in
time SHALL fail the command as `channel-offline` and SHALL drop the REPL session state with its
digest, so the next call runs a fresh exchange and delivers the script again.

#### Scenario: A prompt that never arrives

- **WHEN** the exchange runs over the board's `repl:0` stream but no raw prompt arrives within 1 s
- **THEN** the command fails as `channel-offline`, and a later call runs a fresh exchange instead of reusing the dropped state

### Requirement: The script is delivered once per board session

The daemon SHALL keep, with the board's REPL session, a digest of the script bytes its last successful
delivery injected. It SHALL deliver the script before calling when no digest is held or the bytes
differ, and SHALL skip the delivery when they agree, so the board's VM state survives between
commands. A warm-up's delivery SHALL be recorded the same way, so a call that follows one skips its
own delivery. No digest SHALL be written to disk and none SHALL be checked against the board.

#### Scenario: The second call keeps the board's state

- **WHEN** a script defines a counter and a function that increments it, and that function is called twice in a row
- **THEN** the answers print `1` and then `2`, the first reports `injected: true` and the second `injected: false`, so the script ran once

#### Scenario: A changed script travels again

- **WHEN** the script's bytes change and the same function is called again
- **THEN** the script is delivered again, `injected: true` is reported, and the function comes from the new bytes

#### Scenario: The board copy and the local file are one script

- **WHEN** the next call's bytes are identical to the delivered ones but come from the board's package
- **THEN** nothing is delivered and the call reports `injected: false`

#### Scenario: A warmed board's first call delivers nothing

- **WHEN** the daemon warmed the board's script before anything called it, and a call follows
- **THEN** the answer reports `injected: false` and runs against the state the warm-up built

## ADDED Requirements

### Requirement: The call's board failures keep their kinds

A selector naming a board that does not enumerate SHALL be `channel-not-found`, whether or not a
configuration claims it. A `repl:0` stream the board refuses or a channel that is offline, and an
exchange that ends before both delimiters, when the budget did not expire first,
SHALL be `channel-offline`.

#### Scenario: A REPL stream the board refuses

- **WHEN** the board's control session refuses `stream.open` for `repl:0`, or the channel is offline
- **THEN** the command fails as `channel-offline` naming the board and the channel's refusal, and no exchange runs

#### Scenario: An exchange that loses its delimiters

- **WHEN** an exchange ends before both delimiters while its budget remained
- **THEN** the command fails as `channel-offline` and the REPL session state is dropped
### Requirement: Only a clean delivery is recorded

A delivery SHALL be recorded as the session's digest only when its reply arrived inside the budget
with an empty stderr. A delivery that raised, expired or lost its delimiters SHALL record no digest,
so the next call delivers the script again. A changed script SHALL clear the digest before its
delivery is attempted; a dropped exchange state and an ended session SHALL clear it too. A raised call
SHALL keep the digest and the exchange state, whatever the traceback names.

#### Scenario: An injection that raises is delivered again

- **WHEN** the script raises while it is being delivered, and the next call follows after the script was fixed
- **THEN** that next call delivers the script again and records its digest

#### Scenario: A typo costs no reload

- **WHEN** a call fails because the named function is not defined, and the next call names a function the delivered script defines
- **THEN** the second call reports `injected: false` and runs against the state the delivery built

#### Scenario: An expired call keeps the delivery's digest

- **WHEN** the script is delivered successfully and the call that follows outlives the budget
- **THEN** the digest is recorded, and the next call reports `injected: false`

#### Scenario: A dropped exchange state forgets the script

- **WHEN** the delivery's exchange loses its delimiters
- **THEN** the exchange state and its digest are both gone, and the next call runs a fresh exchange and delivers the script again
### Requirement: A board is warmed at its first enumeration

The daemon SHALL warm a board unprompted, once per session for this trigger, at the first
enumeration that reports its control port. The periodic sweep and
`device.status` SHALL count; `device.run`, `device.provision`, `device.read` and
`device.list` SHALL NOT. A session a call already used counts as warmed.

#### Scenario: A board that appears is warmed

- **WHEN** an enumeration reports a board's control port for the first time in a session, and the cached package holds a script
- **THEN** that script is delivered without a call, and the session holds its digest

#### Scenario: The sweep warms without a request

- **WHEN** the board enumerates and no client asks for anything
- **THEN** the periodic sweep warms it, and the first call that follows reports `injected: false`

#### Scenario: A warm-up runs once per session

- **WHEN** a later sweep or request enumerates an already warmed board
- **THEN** no second warm-up is enqueued for that session by this trigger

#### Scenario: A call before a sweep warms nothing

- **WHEN** a call delivers the script and a sweep later enumerates that board
- **THEN** no warm-up is enqueued, so the digest the call recorded is not delivered over
### Requirement: A publish warms the board it published to

After a `device.provision` whose write, read-back and comparison agreed, the daemon SHALL enqueue one
warm-up for that board, carrying the script section of the compared bytes, when the same enumeration
reported its control port. The warm-up SHALL be enqueued before the provision answer is
written, and the answer SHALL NOT wait for it. It SHALL deliver those bytes without reading the board
back or the host's configuration, and send nothing when the held digest matches them.

#### Scenario: A setup warms the bytes it published

- **WHEN** `hand device setup` publishes to a board that enumerates its control port, and the package's script section differs from what the session last delivered
- **THEN** that section is delivered without a read-back, and the next call reports `injected: false`

#### Scenario: The answer does not wait

- **WHEN** a publish enqueues its warm-up
- **THEN** the provision answer carries its confirmed size without waiting for that warm-up

#### Scenario: A publish matching the held digest sends nothing

- **WHEN** the published script section is byte-identical to what the session's last delivery recorded
- **THEN** no reset and no script are sent, and the VM state the earlier delivery built survives

## REMOVED Requirements

### Requirement: The call's board failures keep their meaning
**Reason**: Its scenario promised `channel-offline` for "a board with no REPL interface", and no REPL interface enumerates any more; the REPL travels the control session's `repl:0` stream and fails there.

**Migration**: The ADDED requirement `The call's board failures keep their kinds` keeps the same error kinds and adds the stream refusal and delimiter loss as `channel-offline`.

### Requirement: Only a successful delivery is recorded
**Reason**: Its scenario made a dropped REPL handle forget the script; there is no REPL handle, and the same failure now drops the exchange state held with the control session.

**Migration**: The ADDED requirement `Only a clean delivery is recorded` keeps every rule and states the exchange-state drop in place of the handle drop.

### Requirement: A board is warmed when the daemon identifies it
**Reason**: Its scenario exempted boards with no REPL interface from warming, and no board has a REPL interface to be exempt for; the warm-up trigger is the control port alone.

**Migration**: The ADDED requirement `A board is warmed at its first enumeration` keeps the trigger, its counters and exemptions, keyed on the control port.

### Requirement: A publish warms the board it wrote
**Reason**: Its scenario sent nothing for a board with no REPL interface, and no board has a REPL interface to be exempt for; the warm-up needs only the control port.

**Migration**: The ADDED requirement `A publish warms the board it published to` keeps the read-back-and-compare gate, the async enqueue and the digest rule.

