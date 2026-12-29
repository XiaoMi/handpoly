## MODIFIED Requirements

### Requirement: The script is delivered once per board session

The daemon SHALL keep, with the board's REPL handle, a digest of the script bytes its last successful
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

### Requirement: A board is warmed when the daemon identifies it

The daemon SHALL warm a board unprompted, once per session for this trigger, at the first enumeration
that reports its control and MicroPython REPL ports. The periodic sweep and `device.status` SHALL
count; `device.run`, `device.provision`, `device.read` and `device.list` SHALL NOT. Its script
SHALL follow the call's rule - the host's configuration first, the board's package second - and
nothing SHALL be delivered when neither names one. A session a call already used counts as warmed.

#### Scenario: A board that appears is warmed

- **WHEN** an enumeration reports a board's control and REPL ports for the first time in a session, and the host's configuration names a script
- **THEN** the script is delivered without a call, and the session holds its digest

#### Scenario: The sweep warms without a request

- **WHEN** the board enumerates and no client asks for anything
- **THEN** the periodic sweep warms it, and the first call that follows reports `injected: false`

#### Scenario: A board with no REPL interface is not warmed

- **WHEN** a board enumerates its control port and no interface 0
- **THEN** no warm-up is enqueued for it, and no file is read over its control port for one

#### Scenario: No script is nothing to warm

- **WHEN** neither the host's configuration nor the board's package names a script
- **THEN** the warm-up ends without a delivery and without a failure

#### Scenario: A warm-up runs once per session

- **WHEN** a later sweep or request enumerates an already warmed board
- **THEN** no second warm-up is enqueued for that session by this trigger

#### Scenario: A call before a sweep warms nothing

- **WHEN** a call delivers the script and a sweep later enumerates that board
- **THEN** no warm-up is enqueued, so the digest the call recorded is not delivered over

### Requirement: A publish warms the board it wrote

After a `device.provision` whose write, read-back and comparison agreed, the daemon SHALL enqueue one
warm-up for that board, carrying the script section of the bytes it just compared, when the same
enumeration reported that board's MicroPython REPL port. The warm-up SHALL be enqueued before the
provision answer is written, and the answer SHALL NOT wait for it. The warm-up SHALL deliver those
compared bytes without reading the board back and without reading the host's configuration.

#### Scenario: A setup warms the bytes it published

- **WHEN** `hand device setup` publishes a package to a board that enumerates its REPL port
- **THEN** the published script section is delivered without a read-back, and the next call reports `injected: false`

#### Scenario: The answer does not wait

- **WHEN** a publish enqueues its warm-up
- **THEN** the provision answer carries its confirmed size without waiting for that warm-up

#### Scenario: A publish to a board with no REPL interface warms nothing

- **WHEN** the board enumerates its control port and no interface 0
- **THEN** the provision answers with its size and no warm-up is enqueued

### Requirement: A warm-up is best effort

A warm-up SHALL be best effort. A board with no script, a delivery that raised, expired or lost its
delimiters, and a control read that failed SHALL leave the session's digest unset, SHALL NOT end the
board's session, and SHALL NOT be retried. No answer other than a later call's own report SHALL
change, and no device status SHALL gain a member saying whether a board is warm. A warm-up that lost
its REPL handle SHALL leave the board's control handle and its session in place.

#### Scenario: A broken script fails no request

- **WHEN** the warmed script raises and a `device list` follows
- **THEN** the list is answered as usual, and the next call reports the script's own failure

#### Scenario: A warm-up is not retried

- **WHEN** a warm-up failed and later sweeps or requests enumerate the same board in the same session
- **THEN** no further warm-up is enqueued for it by a sweep or a request

#### Scenario: A warm-up that lost its REPL keeps the session

- **WHEN** a warm-up's exchange ends without both delimiters
- **THEN** the REPL handle is dropped, the control handle stays held, and the next call opens a fresh REPL and delivers again

#### Scenario: A control read the warm-up cannot finish changes nothing

- **WHEN** the board answers `path-unknown` for its package, or the warm-up's control read fails otherwise
- **THEN** the warm-up ends silently with no digest, and the board's session is left for the next request to judge by its own rule

### Requirement: A delivery without a call is one delivery

A warm-up SHALL send only the script: one raw-REPL exchange framed like a call's delivery, under the
same 5 s budget and the same 1 s bounds entering and leaving raw mode, with the reply's output
discarded. Its digest SHALL follow the call's rule: recorded only when the reply arrived inside the
budget with an empty stderr.

#### Scenario: The warm exchange sends the script alone

- **WHEN** a warm-up runs
- **THEN** what reaches the board is the script between `Ctrl-A` and `Ctrl-D` and no `<FUNCTION>()`

#### Scenario: A warm delivery's output is discarded

- **WHEN** the warmed script prints while it is being delivered
- **THEN** no output is reported anywhere, and the next call's answer carries only what its function printed

#### Scenario: A warm delivery that raises records nothing

- **WHEN** the warmed script raises
- **THEN** no digest is recorded, and the next call delivers the script again and reports the raise
