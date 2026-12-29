# Design

## Context

See `proposal.md` for motivation and `specs/channel-management/spec.md` for the behavioral delta.

The current lease/capture boundary is already safe: `reserve_and_close` reserves the whole group, bumps worker generations, and waits for acknowledged closure before `commit_lend` publishes `lent`. Reconciliation does not reopen leased ports. Release and owner cleanup retain rings, return channels to an offline recovery point, and reconcile without waiting for worker opens. These boundaries must remain intact.

The delta retains the existing scenario label `Lease closes attachments` as a regression identifier, but explicitly changes its outcome from termination to waiting; it is not a remaining closure requirement.

The attachment-specific behavior is what changes:

- `crates/daemon/src/channel/manager.rs` currently drains and closes subscriptions during reservation. Its `AttachmentQueue` holds only live byte chunks and its cursor is an absolute ring position.
- `crates/daemon/src/server.rs` exposes byte-only `AttachmentStream::recv`/`try_recv`, multiplexes input and delivery, and finishes already-issued delivery after `channel.inputEnd`.
- `crates/hand/src/client.rs` accepts only data notifications or errors after the attach acknowledgement. `attach.rs::pump_output` currently treats input errors as terminal, even though the daemon leaves the connection readable after such errors.
- `crates/daemon/src/time.rs` already provides RFC 3339 UTC timestamps at second resolution, exported by `hand-daemon`, which the CLI already depends on.
- The durable spec, `crates/hand/src/skill.md`, and the matching README/design sections explicitly describe lease-triggered attachment termination. Update those descriptions as part of implementation; do not preserve their old behavior as compatibility policy.

## Goals / Non-Goals

**Goals:**

- Retain one subscription and one CLI process across exclusive handoff and recovery, without weakening the close-acknowledgement gate.
- Give lifecycle facts, input refusals, and actual captured bytes an unambiguous order and meaning on the existing attachment connection, so a refusal is never mistaken for a terminal failure.
- Distinguish ownership release from proven recovery, including delayed opens and owner-disconnect cleanup.
- Keep binary stdout/recording and JSONL data framing unchanged on Windows, Linux, and macOS.

**Non-Goals:**

- No reconnect/poll loop in the CLI, persistent cursor, historical lease replay, or waiting new attach command.
- No buffering or later replay of input, including piped stdin; no synthesized representation of the unobserved external-tool interval.
- No new channel state, public lease command, firmware method, timeout/force-release policy, or mixed-version negotiation.
- No general redesign of non-lease offline diagnostics, ordinary input errors, terminal handling, or unrelated stale download documentation.

## Decisions

### D1. Retain subscriptions; do not reconnect

Remove lease-triggered subscription closure from reservation while preserving reservation, worker generation changes, close commands, and commit gating. Already-queued pre-reservation data remains available. No new capture is accepted from the invalidated worker generation. The ring and subscription cursor remain in the original lifecycle throughout lending and recovery.

After a valid same-board reopen, capture continues at the existing absolute ring end. No attach handshake or tail selection is repeated. The CLI keeps its socket, raw terminal guard, stdin escape state, and open recording file.

**Alternative rejected:** Automatically reconnect after `channel-lent`. Reconnection would need a persistent cursor to avoid replay gaps/duplicates, could accidentally follow a mutable alias to replacement hardware, and risks reopening/truncating the record file. The daemon already owns the required lifecycle and cursor.

### D2. Use three typed lifecycle phases, not fake data or errors

Add a shared `channel.lease` notification constant and tagged payload in `crates/contracts/src/channel.rs`, exported through the existing contract boundary. Its phase-specific wire forms are:

```json
{"jsonrpc":"2.0","method":"channel.lease","params":{"dut":"front-lock","channel":"serial:0","phase":"lent","holder":"download"}}
{"jsonrpc":"2.0","method":"channel.lease","params":{"dut":"front-lock","channel":"serial:0","phase":"released"}}
{"jsonrpc":"2.0","method":"channel.lease","params":{"dut":"front-lock","channel":"serial:0","phase":"resumed"}}
```

The payload has no token, timestamp, port, or byte data. `holder` is required for `lent` and omitted for the other phases; use a tagged representation to make invalid phase/holder combinations distinguishable. `dut` follows the attachment's current DUT projection and `channel` remains canonical; input still targets the stable `hw_id`.

Publish `lent` only after the whole UART group commits, not when it is merely reserved. Safe rollback produces no committed-lease lifecycle cycle. Publish `released` once when a committed UART lease ends, through both explicit release and owner cleanup. A replayed completed release does not enqueue another notice. Board-only/no-UART leases enqueue none.

Publish `resumed` only on an accepted current-generation `WorkerEventKind::Opened` for the affected same-board channel. Failed opens, pending opens, stale generations, and daemon shutdown do not qualify.

**Alternatives rejected:** Error responses would still look like failures rather than lifecycle progress; empty/fabricated `channel.data` would contaminate the byte contract; an immediate recovery claim in `channel.release` would contradict its existing non-waiting semantics.

### D3. One ordered, bounded delivery queue

Generalize the manager's queued delivery item to carry `Data`, `Lease`, and an input-refusal item. Only `Data` advances the absolute byte cursor. Change `Attachment::recv`/`try_recv` and the server's `AttachmentStream` boundary to return delivery items rather than only `Vec<u8>`; update all production callers and test doubles.

Enqueue lifecycle and refusal events under the same manager/subscription locking boundary that serializes capture and cursor updates. The server writes each item in queue order: data as `channel.data`, lifecycle as `channel.lease`, and a refusal as an id-less `channel.inputRefused` notification. The normal ordering is:

```text
already-issued data --> lent --> inputRefused (at most once per pause) --> released --> resumed --> recovery data
```

Maintain the fixed 4 MiB per-subscription delivery budget. Data retains decoded-byte accounting. Every queued notice is charged a positive size based on its serialized content, including holder text, so a quiet channel with repeated lease cycles cannot accumulate unlimited zero-byte items; a queued refusal is charged one nominal byte because a continuous pause admits at most one. Apply the existing slow-client close behavior to overflow of either kind; never block lease commit/release or other subscriptions on a client's consumption. Normal terminal close retains the existing queue-discard behavior.

The `channel.inputEnd` path drains already-issued items without waiting for future lease release or recovery, then closes as before. Lifecycle events must not make EOF/escape wait for an external tool.

**Alternative rejected:** An independent notification channel or status watcher would race byte delivery, could coalesce distinct lease cycles, and would need another memory bound and ordering protocol.

### D4. Order input refusal with its lease context

Keep daemon-side write gating authoritative. Do not pause the stdin thread and retain unread input for later sending: that would allow terminal/pipe buffers to replay stale commands after recovery. Continue consuming input and applying the escape machine; rejected input bytes are discarded, not retried.

Add an attachment-aware input-refusal path so rejection at the manager's state check enqueues a `channel.inputRefused` item into that subscription's delivery queue under the same state lock as the lease phase decision. The subscription remembers that it already announced a refusal for the current pause, so repeated input cannot flood the queue; clear that suppression on `resumed` and on ordered live data that proves an uncommitted reservation rolled back. The server must not immediately write a `channel-offline` error ahead of pending `lent`/`released` notices. This matters because the existing serve loop may select input before it selects queued output. This changes diagnostic ordering, not permission to write; `channel.send` keeps its existing request/error behavior.

The CLI output pump maintains lease-wait context:

| Received item | CLI behavior |
| --- | --- |
| `lent` | Print lending progress; enter lease waiting. |
| `released` | Print release progress; remain waiting for actual capture. |
| `resumed` | Print capture confirmation; clear wait context and warning suppression. |
| `channel.inputRefused` | Nonterminal in every pause state, including before `lent`; print the first timestamped input-refusal warning for this continuous pause only. |
| Any structured error | Existing terminal handling, including an ended binding or a worker failure that arrives during a pause. |

A refusal seen before any lifecycle notice can establish tentative warning context, without fabricating a committed lifecycle notice. If that reservation rolls back, subsequent ordered live data without a committed lease cycle clears tentative warning suppression. A `lent` notice does not reset an earlier warning from its reservation. A later lease before recovery continues the same uninterrupted pause; reset suppression only on actual recovery, not on release.

Ordinary worker/discovery/attribution errors must not be blanket-suppressed. The implementation and tests must distinguish explicit pause gating from independent faults and retain the stable-board check and the pre-reservation write/close-ack rules. Because a refusal is now its own notification, the CLI never infers terminality from error kind plus pause state: an error is always terminal.

**Alternatives rejected:** Reusing `channel-lent` for recovery refusals would misreport ownership; keeping `channel-offline` nonterminal while pause context is set would swallow a genuine ended-binding close; sending a terminal marker before the close would add a second signal for one failure.

**Alternative rejected:** Treating all errors as nonterminal hides genuine faults; silently discarding input hides operator mistakes; holding stdin until recovery turns rejection into delayed input.

### D5. Track recovery eligibility on the affected subscriptions

Associate recovery eligibility with subscriptions that actually observed a committed lease, rather than broadcasting `resumed` on every open:

- Commit enrolls each currently live subscription in the committed cycle and enqueues `lent`.
- Lease end enqueues `released` for those subscriptions and marks them awaiting same-board capture.
- A current-generation successful open enqueues `resumed` for the enrolled, still-live subscriptions once and clears their eligibility.
- Failed opens and deferred settings changes preserve eligibility across retries.
- A new lease supersedes an unfinished recovery; no old worker generation or intermediate failed attempt can produce a spurious confirmation.
- New subscriptions accepted after release do not inherit eligibility or receive retrospective notices.

Use the existing channel/lifecycle and worker-generation boundaries rather than adding a public lease-history identifier. Lifecycle retirement still closes its subscriptions with a structured `channel-offline` error, which the CLI keeps terminal. It must not transfer pending notices, cursors, input destinations, or recovery eligibility to another `hw_id`.

**Alternative rejected:** A slot-only boolean broadcasting to all subscriptions would produce `resumed` for new attachments that never saw the lease, and an unconditional `Opened` notice would turn cold starts and unrelated offline recovery into lease events.

### D6. Render progress locally, preserving payload output

Add a dedicated stderr renderer using the existing `hand_daemon::now_rfc3339` formatter. Timestamp each rendered lifecycle/warning line locally; do not add timestamps to the wire. Keep English text consistent with the CLI. A normal cycle looks like:

```text
2026-11-09T08:12:31Z serial:0 lent to download; waiting for the lease to end (Ctrl-A Ctrl-C detaches)
2026-11-09T08:12:47Z serial:0 lease ended; waiting for capture to resume automatically
2026-11-09T08:12:49Z serial:0 capture resumed
```

The optional input warning within that pause is:

```text
2026-11-09T08:12:35Z serial:0 input was not sent while the channel is unavailable; discarded input will not be replayed
```

Flush complete diagnostic lines, escaping control characters in free-form holder/error text. Do not insert separators, newlines, timestamps, notices, or warning objects into stdout or recording. Raw stdout remains captured bytes only; JSON stdout remains the existing three-field data objects. Do not change stdout terminal mode to improve stderr positioning: stdout and stderr may visually interleave when shown on one terminal, and the timestamp aids recognition without promising a separate physical screen line.

Make notice rendering fallible using the existing local output error conventions rather than a panic-prone print macro. Normal byte rendering, broken-stdout detach, recording errors, and terminal restoration remain unchanged. Progress lines do not masquerade as structured command failures. A later real streaming failure can follow earlier progress and still uses the existing structured error payload.

**Alternatives rejected:** Local-time formatting would need timezone/platform handling inconsistent with existing logs; daemon event timestamps would change the wire without being needed for rendering; JSON status objects on stdout would break consumers and recordings.

### D7. Prove the sequence at all existing boundaries

Use existing Rust fake enumeration/workers and scripted endpoint tests; no real flashing is required for the protocol assertions.

- Manager tests cover retained cursors and queued bytes, gated group commit, rollback, explicit/idempotent/owner cleanup, retry until actual `Opened`, repeated leasing before recovery, no-UART silence, replacement identity, one refusal notification per pause, and bounded notice-only queues. Retain the existing assertions about worker closes, frozen rings, unrelated channels, and shutdown.
- Server tests verify the wire shapes, ordered event dispatch, the exact `channel.inputRefused` frame behind its lifecycle context, and the existing `inputEnd` drain for a waiting subscription. Update every `AttachmentStream` double, including the Windows slow-dispatch double.
- CLI endpoint tests keep stdin open across a scripted cycle, prove no second attach request, verify raw and JSON stdout plus recording byte-for-byte, and prove rejected input is not replayed. Test refusal before the lending notice, refusal during offline recovery, warning suppression, repeated cycles, a terminal structured error during a pause exiting non-zero, and unchanged terminal errors.
- Native Unix PTY and Windows console tests prove raw mode persists, escape exit still works during waiting, and entry mode is restored. Native Windows pipe tests prove EOF drains and detaches without waiting for lease completion.
- Timestamp tests check UTC second-resolution syntax and use the existing deterministic formatter for fixed instants; do not assert exact current wall-clock values or that adjacent events have distinct seconds.

All four standard Cargo checks are required on native Windows, Linux, and macOS for implementation acceptance. Shared protocol tests plus target compilation are not substitutes for native transport/terminal execution. No host capability is deferred.

## Risks / Trade-offs

- **A release may not reopen the port promptly** -> The second line says it is waiting, and the third line is emitted only on proven capture. Ordinary retry remains unbounded while stdin stays open; the operator can detach.
- **Input may arrive before progress is visible** -> Daemon gating still rejects it, the refusal arrives as `channel.inputRefused` and is nonterminal before any notice, and refusals share ordered delivery with their wait context.
- **Lifecycle-only traffic can grow memory** -> Charge every event to the existing delivery budget and isolate overflow to the slow client.
- **Terminal stdout/stderr can interleave** -> Keep payloads untouched, provide recognizable timestamp prefixes, and avoid claiming screen-level separation.
- **A different board appears after release** -> Keep the existing lifecycle close, delivered as a terminal error, and stable input identity instead of silently reattaching.
- **The new notifications are incompatible with old clients** -> Deploy daemon and CLI from the same build, retaining protocol `1`; no compatibility fallback is claimed.

## Migration Plan

1. Land contract, manager, server, CLI, and tests together; do not deploy a daemon-only or CLI-only intermediate version.
2. Replace only the relevant attachment/lease descriptions in `crates/hand/src/skill.md`, `README.md`, and `doc/design.md`. The existing skill-manual contract already requires those descriptions to match channel-management, so no new manual capability is needed.
3. Run the declared native-host checks and review the delta against preserved lease safety and payload assertions before deployment. Validation of these planning files is not implementation verification.
4. Stop the old daemon and install/start matching binaries. Existing leases and ring contents remain process-local and do not survive this restart; operators still close external tools before restarting a daemon.
5. Rollback uses the same coordinated daemon/CLI replacement and restart; the old behavior again terminates attachments on lending. No persisted schema or data migration is needed.
