# Design — settle-cold-start-opens

## D1 The race and why it is a command bug, not a test artefact

`apply_binding` (`manager.rs`) sends `WorkerCommand::Open` and records `pending_open`;
the `Opened` event is applied by `apply()` on whichever task drains the event channel -
in production the background loop `spawn_background` starts. A state-reporting command
(`channels`, `list`, `send`) returns from `reconcile` as soon as the snapshot is applied
and then reads `rows()` or the slot: the slot is still `Offline` because no event has
been applied yet. The window is one worker open round trip, so it is wide enough to lose
under load and narrow enough to pass in isolation - a genuine defect in what a command
reports, not flakiness in the harness.

## D2 Where the wait goes, and which commands have it

`reconcile` is called from commands and from recovery paths. The public `reconcile()`
keeps its signature and waits; an internal recovery entry point skips the wait, and
`release`/`release_owner` call it. This keeps the lease requirement literal: release
triggers reconciliation immediately and does not wait for capture to resume.

The wait belongs only to answers that carry channel state or act on it: `channels()`,
`list()` and `send()`. It sits in `reconcile`, which those three call before their own
checks - for `send`, its lease and target checks - so the wait is per command and not per
channel: a `send` that
would succeed, or that would be refused as lent or unknown, still pays at most the bound
for an unrelated channel's open in flight. Narrowing it per channel would mean asking
`send`'s target before reconciling, which is exactly the ordering its own checks rely on
(`target` resolves against the freshly applied snapshot), for a bounded cost on a rare
path; D9 keeps the constant and the reviewable shape instead. The others perform no open-settle wait, because their
answers do not become more correct by waiting: a read of history is the same bytes whichever port
state the daemon holds, and a subscription or a lease names a channel rather than a
state. One standing rule also forbids waiting on the lease-conflict answer: attach
"fails immediately with the same kind instead of waiting for release", so attach and
lend keep answering `channel-lent` at once while another port's open is in flight. This
declines only the open-settle wait: a lend's acquisition still awaits the close
acknowledgements the lease requirement demands, and a worker blocked inside an open
therefore delays that close for as long as the open takes - unchanged behaviour, because
the ack wait is the acquisition's own rule and never this wait's. Keeping the wait out
of those paths keeps their latency unchanged while a port is stuck.

## D3 What is waited for: pending opens, not per-pass dispatches

An earlier sketch recorded the opens one pass dispatched and waited only for those. The
background poll makes that insufficient: the poll can dispatch the cold-start opens and
return, and a command arriving immediately afterwards dispatches nothing (the slots are
`pending_open`, so `apply_binding` does not re-send), reads `offline` and reports it. So
the condition is "the bound lifecycle has a slot with `pending_open`". Steady state has
none, which is the zero-cost requirement, and the cold start is deterministic under
either interleaving: whoever reports state last waits for the outcome.

## D4 How the wait is woken without loss

A `tokio::sync::Notify` lives on the manager. `apply()` notifies after a slot's outcome
lands. The waiting loop arms `notified()` first, then re-checks the condition under the
state lock, then races the notification against the remaining deadline. Arming before
the check closes the lost-wakeup window: an outcome applied between the check and the
wait raises the notification the loop already holds. The state lock is never held across
the await, so the event drain is never blocked by a waiter.

## D5 The bound, and the locks around it

One constant, 300 ms: below any human-visible stall and far above a healthy USB open,
which is what a command is waiting for. The deadline is computed once per wait, so a
storm of notifications cannot extend it. On expiry the command reports what it sees -
`offline` rows, no invented detail - exactly as it did before the wait existed.

The waiting is not part of applying a snapshot, so both mutexes are released before it:
the state lock after the snapshot is applied, and the reconciliation lock too. Holding
the reconciliation lock across the wait would queue a concurrent release or another
command behind it for up to 300 ms, which is the delay this change exists to remove on
one path and must not add on another. Snapshot ordering is unaffected, because applying
is still fully serialized; only the observation that follows is waiting.

A slot whose generation is bumped - by a close, a lease, or a newer snapshot applied by
another reconciliation - stops being `pending_open`, but those paths raise no
notification. A waiter already asleep in that case returns at the deadline instead of on
the instant its condition cleared. The outcome is bounded either way.

A worker that never answers its open keeps `pending_open` set, and then every
state-reporting command pays one bound until the attempt ends. That attempt ends only when
the worker itself answers it - successfully or with a failure, which D6 clears at once -
or when the slot is invalidated by a close, a lease or a replacement; a reconciliation
cannot retry a slot that is still pending. This is the price of the bound being per command rather than per attempt, and it
is accepted: an open that never returns at all is a wedged port, and one bound per command
is still a command that answers.

## D6 Failure is not masked

`OpenFailed(reason)` clears `pending_open`, sets `Offline` and keeps the reason, and
notifies; the waiter re-checks and returns at once. So the occupied-port case still
reports `offline` with `the port is occupied` in the daemon's status-row detail - the
`channel.list` row carries no detail, before or after this change - and does not sit out
the bound. Nothing
retries inside the wait: the retry stays the next reconciliation's business.

## D7 Recovery paths keep their behaviour

`release`/`release_owner` end a lease, mark the group offline and reconcile to start the
recovery opens; they must not wait for those opens (lease requirement). They call the
no-wait entry point. Connection-closure cleanup reached through
`drain_connection_closures` runs inside whichever reconciliation drains it, so a
state-reporting command that drains it inherits that command's wait and a recovery one
does not.

## D8 Determinism and evidence

The fake backend gains an open gate: `hold_open()` makes the factory block inside an
open until `release_open()`. `open_calls()` already counts attempts and is incremented
before the gate, so a test observes "the worker is provably inside the open" through the
existing counter - no second counter is added. The new cases drive the production path
(`spawn_background`, so the background loop owns the receiver) and never call `settle`,
which is the test-only drain. The test waits until every port reports an attempted open,
asserts the command's future is still pending, then releases the gate. The
never-answering case asserts the same pending observation and then that the command
returns within the bound. The failure case uses the same skeleton with `fail_open` set, so on the unfixed tree it
is red for the reason the change removes (the command answered before the attempt
settled) and after the fix it proves the failure both ends the wait and keeps its detail.

Red evidence has two sources: that run on the unfixed tree for the three cases the fix
changes, and a temporary, diff-verified mutation for each later witness - `send` pointed
back at the no-wait entry point (three cases exit 101), and `attach`/`lend` back at
`reconcile()` (two cases exit 101 at the full bound) - because a witness's claim is that
the behaviour it names keeps it green. Green evidence is the fixed tree, with every new
case repeated tens of times from one binary. The no-wait guards assert against
`NO_WAIT_MARGIN`, a third of the bound, documented at its definition: they must fail a
path that pays the bound while tolerating a loaded host.

## D9 Out of scope

No new state, public field, contract member, error kind or timing knob; no change to
`channel.list`, the lease wire, the poll interval, `hand-fw`, the package format or the
download path. The 300 ms bound is a constant, not configuration. The `Notify` is
private manager state.
