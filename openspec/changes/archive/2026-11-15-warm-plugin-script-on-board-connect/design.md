# Design — `warm-plugin-script-on-board-connect`

The call already keeps, with the board's REPL handle, the digest of the bytes it last delivered
(`replace-plugin-run-with-hand-call`). Warming adds no new mechanism; it moves the first delivery
earlier, to the two moments the daemon already knows the bytes: when a board is identified, and when a
publish has just compared them.

## D1. Two triggers, one rule

A board is warmed when a read of the bench reports **both** its control port and its MicroPython REPL
port (`bench.ports` and `bench.repl_ports` in the same snapshot), at the first such moment in a
session. The periodic sweep and `device.status` qualify. Four deliberately do not: `device.run` is the
delivery itself, and enqueueing a warm before it would move the delivery into another turn while
robbing the answer of the `injected: true` a first call must report; `device.list` answers from
discovery, whose `DeviceList` carries no REPL port at all; `device.provision` has a trigger of its own
(D4) and must not warm twice with two different byte sources; and `device.read` stays a pure read,
because `hand plugin info` is one and its requirement says the script is never executed - a warm-up
that executed it there would break a guarantee this change does not touch. The sweep covers that
cadence within a second, so nothing is lost by excluding it.

The two-port rule is not cosmetic: a board that enumerates its control interface and no REPL cannot be
delivered to at all, and warming must not add a `fs.get` to the existing control-only test suites.

## D2. Once per session, no retry

`Session` carries a flag that the first warm-up this trigger enqueues flips; a later sweep or request
leaves the board alone, whether the warm-up succeeded or failed. A session a call already used
counts as already warmed - the call was the delivery attempt - so a warmed-nothing session is not
retried either; that also keeps the cap from re-delivering over a digest the call just recorded. The cap
belongs to the identification trigger: a publish warm (D4) is a separate, narrower trigger with bytes
of its own, and it enqueues even when the session was warmed before. The flag lives and dies with the
session, like the REPL handle and the digest, so a session the sweep forgot (a board that stopped
enumerating) starts over, warmed again.

## D3. The sources are the call's sources

Local first: the host's configuration for `hw_id` names a document and its script, resolved by the same
`plugin::local_script` path a call uses. Otherwise the board's published package supplies the script
section, read over the same control handle and through the same structural reader (`board_script`).
Neither: nothing is delivered, and nothing is reported - the warm-up is a no-op rather than a failure.
A corrupt local document is not a warm-up failure to swallow silently and continue: it is the call's
`config-invalid`, so the warm-up ends without a delivery and leaves the next call to report it exactly
as today.

## D4. A publish warms the bytes it compared

`device.provision` already holds the confirmed bytes in the turn. Before the answer is written - so
that the session's order, not a race, decides what a following call finds - the daemon enqueues one
warm turn whose source is that package's script section, extracted with the
`plugin_package::inspect` section table - the same reader `plugin info` and the board fallback use.
No read-back and no configuration read: the bytes are the ones the board just confirmed byte for byte,
so the warm-up delivers exactly what a `hand call` from the binding `device setup` installs would
deliver - or what the board copy holds, if the binding is moved aside.

Nothing awaits the warm turn, so `device.provision`'s latency and its three-member answer are
unchanged, while the session's serial order guarantees that a `hand call` issued after `device setup`
returns is served after the warm turn and therefore reports `injected: false`.

## D5. A delivery without a call

`repl.rs` gains a delivery-only entry point beside `call`: it sends the script between `Ctrl-A` and
`Ctrl-D`, reads the one reply, and reports the same three outcomes the delivery half of a call reports
(clean, raised, expired) plus the delimiter loss the framing already classifies. It sends no
`<FUNCTION>()`, so nothing is called and no function name travels. The 5 s budget is the call's, the
1 s bounds entering and leaving raw mode are the call's, and the reply's output is discarded - a
warm-up has nobody to report stdout to, and the next call's answer must carry only what its function
printed.

## D6. Best effort is the requirement, not a shortcut

Nothing may regress because warming failed: the sweep cannot surface an error, no answer other than a
later call's own report may change, and `device.status` gains no member saying whether a board is warm.
So a warm-up that raises, expires or loses its delimiters leaves the digest `None` and the control
session alive; only the REPL handle follows the existing rule (a lost delimiter pair drops it). A
control read the warm-up cannot complete is the one place the rules meet: `path-unknown` means there is
nothing to warm and ends the warm-up silently, while any other control failure leaves the session for
the next request to judge by its own rule - a warm-up has no caller to justify repairing or dropping a
session behind their back. The next `hand call` then behaves exactly as it does today: deliver, then
report the script's own failure if it has one.

Silence also means no new logging surface: the change touches no logging module, so a failed warm-up
is observable only through the absence of the digest it would have left.

## D7. The sweep is a turn source, not a second owner

The sweep is a background task in `server.rs` that enumerates through `Control::bench()` - the same
call a request makes - and then asks `Control::warm` for each board it has not warmed. Because it uses
`bench()`, it inherits the rule that a board absent from that read has its session forgotten, so an
unplug frees the REPL port at the next sweep instead of at the next request. The interval reuses
`POLL_INTERVAL` (1 s), the cadence the channel manager already runs at.

`serve_inner` gains one parameter beside its `background: Option<Background>`: a warming option,
`Option<Duration>`, which enables the sweep at that interval **and** the request-triggered warms.
Production passes `Some(POLL_INTERVAL)`; the existing integration tests pass `None`, which disables
warming entirely, so 53 scripted REPL suites cannot have a warm steal a delivery they expect or flip an
`injected: true`. The new cases opt in with a short interval.

## D8. Ordering and budget

Warm turns are ordinary turns of the board's session: one at a time, in arrival order, no priority
class. A call queued behind a warm-up waits for it but is not charged for the wait - its budget starts
at its own first byte - which is the rule `device.run` already states. Adding a priority would make a
call's own delivery and its queueing disagree about who owns the board.

## D9. What the answer still means

`device.run`'s eight members do not change. `injected` keeps meaning "delivered during this turn", so a
warmed board reports `injected: false`; `source`, `document` and `script` name the copy the *call* used,
not the one the warm-up used, because that is what the client asked about.

## D10. Failure surfaces stay put

No new error kind (sixteen stay), no new IPC method, no new request or answer member, no board protocol
method, no firmware change, no client timeout. A warm-up cannot fail a request, so it needs no kind of
its own; the failures it encounters are the ones `hand call` already reports when it meets them next.

## Risks

- **The daemon now holds interface 0 of every board it has seen.** Confirmed by the operator: it is the
  price of a first call that reports `injected: false`, because a digest without a held handle can be
  invalidated by any other tool that resets the board.
- **One enumeration per second.** Measured under 10 ms per `device list` round trip, and the channel
  manager already enumerates on the same cadence.
- **A warm-up's raise is invisible until the next call.** Intended: the call is where a person is
  looking, and the traceback is reported with the same kind and wording as today.
- **A board that is published to but has no REPL interface is not warmed.** Intended: there is nothing
  to deliver over.
