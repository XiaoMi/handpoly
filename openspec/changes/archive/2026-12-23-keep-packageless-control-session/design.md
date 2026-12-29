# Design

## Context

See proposal.md — Why. The behavior lives in three places in
`host/crates/daemon/src/control/mod.rs`:

- `serve` answers a `Turn::Read` and returns `failed = true` for **any** `get_file` error, which
  ends the worker and drops the session's port. `ReadError` already distinguishes a board answer
  (`kind: Some(_)`) from a transport failure (`kind: None`), and `ReadError::is_path_unknown`
  already names the package-less board's answer.
- `Control::answer` forgets the session for **any** `Err` it receives, so the caller repeats the
  worker's decision. It has no way to know whether the error came from the board.
- `Control::package_needs_fill` asks for a fill while the session is live and `packages` holds no
  entry for the board. A package-less board never gets an entry, so
  `server.rs::warm_bench` re-reads `/product/plugin.pkg` on every one-second sweep.

`server.rs` needs no change: it already asks `package_needs_fill` before reading and discards the
fill's answer. The sweep, the cache and `Control::package` are otherwise as the specs describe.

## Goals / Non-Goals

**Goals:**

- One rule for dropping a session, applied by the worker and by the caller alike: only a failure
  without a board answer ends it.
- One package judgment per control session, decided by the session's own worker, that stops the
  repeated package read on a board which publishes no file.
- No change to what `device list`, `call`, `download`, `board_script` and `plugin info` /
  `device dump` observe: `Control::package` keeps meaning "a cached package", and an explicit read
  keeps reading the board.

**Non-Goals:**

- No new `CachedPackage` variant, no new error kind, no wire, IPC or firmware change.
- No change to `Turn::Describe`, `serve_stream_turn`, `Turn::Provision` failure handling,
  `Turn::Call` / `Turn::Warm` reservation logic, `next_turn`'s `idle()` handling, or the
  `enqueue` send-failure recovery.
- No change to `server.rs` production code.

## Decisions

### D1 — Only a failure without a board answer ends a session

`Turn::Read` in `serve` sends `Err(error)` to its caller and returns `failed = false` when
`error.kind.is_some()`, and keeps `failed = true` when `error.kind.is_none()` — a failed open or an
exchange that ended without an answer. `Turn::Read` on `Ok` still returns `false`. Other turns
keep their current `failed` values.

*Alternative considered:* treating only `path-unknown` as survivable. Rejected: the session's loss
is about the link, not about which error the board chose; every other board-answered error would
keep reopening the port once a second in the same way.

### D2 — `answer` decides forgetting by a fatal predicate, not by inspecting the session

`Control::answer` takes a `fatal: impl FnOnce(&E) -> bool` and calls `self.forget` iff the result
is an error the predicate calls fatal. `read` passes `|error: &ReadError| error.kind.is_none()`;
`ping`, `provision`, `describe` and the `stream_*` callers pass `|_| true`, which is their current
behavior. The `Err(SESSION_ENDED)` it builds for a dropped reply channel stays fatal for every
caller.

*Alternative considered:* keeping `answer` as it is and asking `session.commands.is_closed()`
after the await. Rejected: the worker may not have exited yet when the caller looks, so a live
worker would be forgotten and the next request would open a second concurrent session on the same
port. The predicate is decided by the worker and the caller from the same fact, the error itself.

### D3 — A per-session `package_judged` flag, not a cache entry

`Session` gains `package_judged: AtomicBool`, false for every new session. `CachedPackage` and
`Control::package(hw_id) -> Option<CachedPackage>` stay exactly as they are, so a package-less
board still has no cached package and every consumer keeps its current behavior.

*Alternative considered:* a third `CachedPackage` variant meaning "the board has no package".
Rejected: it would change `package()`'s meaning and every consumer that matches on it, for a state
that only the sweep needs.

### D4 — The worker sets the flag, before it answers

`SessionRefs` carries a `Weak<Session>` and records the judgment through a `mark_package_judged`
helper that upgrades it temporarily and stores `true` before the reply is sent, so the worker that
performed the exchange marks its own session. The weak handle is deliberate: an `Arc<Session>` held
by the worker would keep the session's `commands` sender open and the session alive past its own
replacement.

- `Turn::Read` on `Ok` with `path == PACKAGE_PATH`: `mark_package_judged` runs beside the existing
  `store_fenced` cache write, which runs as today.
- `Turn::Read` on `Err` with `path == PACKAGE_PATH` and `error.is_path_unknown()`:
  `mark_package_judged` runs before the error is answered. A board-answered error that is not
  `path-unknown` leaves the flag alone, as `The package is read once per session` states.
- `Turn::Provision` on `Ok` with `path == PACKAGE_PATH`: `mark_package_judged` runs, so a session
  opened by `device setup` is already judged.

An upgrade that finds the session already gone stores nothing, so a late answer from a replaced
session cannot touch the replacement. The `store_fenced` / `with_live_session` fencing around
`packages` and `descriptions` is unchanged.

*Alternatives considered:* setting the flag in the caller after `answer.await` — rejected, because
the caller cannot tell a board-answered `path-unknown` from another read error without inspecting
the error, and a caller-side write after a session replacement would judge the wrong session.
Holding an `Arc<Session>` in `SessionRefs` — rejected, because the worker's strong handle would
keep `commands` open and leave a replaced session's worker running.

### D5 — `package_needs_fill` asks about the session only

`package_needs_fill` reads the `Arc<Session>` under the single `sessions` lock and returns true iff
the session is missing, its port differs, `commands.is_closed()`, or `!package_judged`. It no
longer consults `packages`. `Control::read` is not gated by the flag, so `plugin info` and
`device dump` keep reading the board on every request.

*Alternative considered:* `!packages.contains_key(hw_id) || !package_judged`. Rejected: the flag
already records that this session asked the board, so the cache map would be a second source of
truth taken under a second lock, and it cannot express "the board answered that no file is
published".

### D6 — Session replacement is unchanged

`session()` still removes the board's `packages` entry when it replaces a map entry, and a new
`Session` starts unjudged, so a board that lost its session — unplug, replug, or a transport
failure — judges its package again at the next enumeration.

### D7 — Requirement text length

`A lost board is dropped, not repaired` is rewritten to say "fails without a board answer" and to
keep every existing rule. The main spec enforces 500 characters per requirement description
(`openspec validate --all --strict` is green today and flags a longer one after archive), so the
existing sentences are compressed without changing their meaning and the new rule is carried by the
two added scenarios (498 characters). `The package is read once per session` is rewritten the same
way (497 characters): every existing rule kept, the judgment, the no-further-read rule and the
non-`path-unknown` retry exception stated in the description, and six scenarios added.

### D8 — Rust comment rule

The daemon half carries no non-rustdoc comments: rationale lives here, behavior lives in the
specs, and test scenarios are documented as rustdoc on the test functions. Comments that exist
today and are not touched by this change stay.

## Deferred / Limitations

These are deliberate limits of this change, not oversights:

- `Turn::Describe`: a `board.describe` answered `unsupported-method` still ends the session, so a
  manager reconcile can retry a description once per sweep. Deferred, unchanged.
- `serve_stream_turn` reduces its errors to `String` and treats every `Err` as fatal, and
  `next_turn`'s `idle()` error still ends the session. Deferred, unchanged.
- A board-answered package read error that is not `path-unknown` does not judge the session, so
  cache fill MAY read that board's package again on a later sweep of the still-open session. This is
  the exception the change delta states in `The package is read once per session` — "Other
  board-answered errors do not judge it, so fill MAY read again on a later sweep" — with the
  scenario "Another board error does not judge the session". Accepted: no session churn, and a
  board that answers a package read with a transient error keeps being asked.
- `package_or_fill`'s waiting budget for `call` and `download` on a package-less board is unchanged.
- No new end-to-end harness with a real `ChannelManager` and a real `Control` under `tests/`; the
  existing `control/tests.rs` fake-board harness and `tests/serve_control/warm.rs` carry the
  coverage.

## Risks / Trade-offs

- [A session that should be dropped survives a board-answered error] → The worker still ends the
  session on any failure without a board answer, and `next_turn`'s `idle()` error and
  `serve_stream_turn` still end it, so a dead link is not kept alive by a board answer.
- [Caller and worker disagree on forgetting, leaving an orphan worker] → D2 derives both from the
  same predicate over the same error value; every other caller passes `|_| true`, which is the
  behavior they have today.
- [A judged session hides a package published behind the daemon's back] → An explicit `device.read`
  still reads the board and refreshes the cache, and a new session judges again; a board whose
  file appears without a provision is still discovered by a replug, a `device setup`, or
  `plugin info`.
- [Flag read/write races] → The flag is a single `AtomicBool` per session, written by that session's
  worker and read under the `sessions` lock; a late write from a replaced session reaches only the
  replaced session's own flag.
- [Windows behavior unverified on this host] → The change is platform-independent daemon code with
  no `cfg` branch; native Windows execution stays unverified and must be reported as such.

## Migration Plan

None. The change is internal to the daemon process: a restarted daemon serves the new behavior, no
state, file, wire format or IPC result migrates, and an older daemon keeps its current behavior.
Rolling back is rebuilding and restarting the previous daemon.

## Open Questions

None.
