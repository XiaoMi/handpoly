# Design

## Shape

```text
hand plugin info --device HW_ID [--json]
  └─ ensure a daemon answers (lazy start); no client deadline
     └─ device.read {hw_id, path: "/product/plugin.pkg"}
        └─ Control::read  ── one turn of that board's held session ──
           └─ ControlBackend::get_file  ── fs.get blocks to the last byte ──
        └─ answer {hw_id, path, data(base64)}
  └─ plugin_package::inspect(&bytes) -> Layout      (host-side, structure only)
  └─ print {hw_id, path, package:{total_bytes, sections}}
```

## Why a daemon method, and which one

The board's control port is exclusively held by the daemon's session; a CLI that
opened it itself would fail with `EBUSY`, and would defeat the serialization the
previous change established. `fs.get` therefore has to be issued from inside that
session, which means a daemon method. `device.read` is the smallest one that
carries no new board capability: one request, one path, one read to the last
block, one answer - no chunk offsets, no streaming, no cursor a caller must resume, because
`Link::get_file` already loops `fs.get` blocks to the end and returns the bytes.

The alternative, reusing `device.provision`'s shape with an empty `data` member,
would encode "read" as "write nothing", and its result (`{hw_id, path, size}`)
carries no bytes. A general `fs.*` passthrough method would expose four methods
where this command needs one and would let a client write arbitrary paths through
a daemon method that no requirement describes. Neither is worth the coupling.

The method is `device.read` rather than `device.get`, to sit beside the board
protocol's `fs.get` without inviting a guess that it is the same call: the daemon
performs it and answers the bytes as one file.

## The session turn

`Turn::Read { path, reply }` joins `Turn::Status` and `Turn::Provision` on the
queue of the board's session. Its worker branch opens the port if this is the
session's first turn, calls `get_file`, and answers. It follows the same lifecycle
rules the session already has, unchanged:

- the request is served after the turns queued ahead of it for the same board, and
  does not delay another board;
- a failed exchange forgets the session, so the next request re-enumerates and
  opens a fresh one; nothing is retried or replayed;
- a port that no longer matches a fresh enumeration is dropped before the request
  answers;
- a departed client's queued turn is abandoned untouched by the worker's
  `reply.is_closed()` check, which is why the turn carries a reply channel like the
  others;
- `hand daemon stop` closes the sessions as it already does.

A read is bounded by the link's per-exchange timeout, like every other exchange,
so it cannot hang a board's queue indefinitely.

The read is the one backend call whose failure the daemon must classify, because
"the file is not there" and "the board stopped answering" are different answers
for the operator. `ControlBackend::get_file` therefore reports
`ReadError {kind: Option<&'static str>, detail: String}`, where `kind` is the
board's own error word when the board answered with one (`path-unknown`,
`malformed-frame`, ...) and `None` for a transport failure. `device.provision`'s
read-back keeps its present behaviour by reporting every `ReadError` as a
provisioning failure; only `device.read` reads `kind`.

## The reader

`plugin_package::inspect(&[u8]) -> Result<Layout, PackageError>` is a second
producer of `Layout` beside `build_with_layout`, and it enforces the rules the
`product-plugin` spec already states as byte invariants:

| Rule | Spec requirement |
|---|---|
| 4-byte `HPKG`, version 1 | Package header |
| `header_len` = 16 + `entry_count` × 12, `entry_size` = 12 | Package header |
| `total_len` = file length, last section ends there | Package header |
| exactly one manifest and one script, type 0 refused, type > 2 kept | Product plugin package |
| offsets 4-byte aligned, strictly ascending by type, non-overlapping, ≥ `header_len` | Package padding and bounds |
| every gap byte 0 | Package padding and bounds |
| section ends inside `total_len`, no overflow | Package padding and bounds |

`PackageError` carries one sentence naming the rule that broke, which
`config-invalid` reports verbatim after the path - the same way a malformed
document names its member. The reader returns `Layout`, never the bytes, so
`plugin info` and `plugin check` cannot report different offsets for the same
package: both print a `Layout` through the same `section_object`/`section_line`
helpers in `output.rs`.

A type above 2 stays in `sections` and is reported with `type`, `offset` and
`length` and no `name`, exactly as the check reports an unnamed section. The
manifest and script payloads are not parsed: no document, version, model, channel
or script is ever produced, so "structure only" is enforced by the return type,
not by discipline.

The previous change's test-only decoder and this reader answer the same questions
from the same bytes; the reader is the production copy, and the test double is
retired in its favour so two implementations cannot disagree. Its tests keep the
byte-level cases: the canonical vector, and one refusal per rule.

## The command

`crates/hand/src/plugin_info.rs`, modelled on `provision.rs`:

- `--device <HW_ID>` is validated as 16 uppercase hex digits before any endpoint
  is resolved, so a bad spelling fails with no daemon involved;
- the endpoint is resolved and the daemon ensured as `device status` does, through
  the existing deadline-free call path - the daemon's per-exchange budget is the
  only bound, and the CLI adds none;
- the answer's bytes are decoded and inspected; the result is rendered by
  `output::plugin_info`, which reuses the check's section helpers;
- stdout stays empty on every failure; the kind is forwarded from the daemon when
  the daemon decided it.

The path is fixed at `/product/plugin.pkg`: the package is published at exactly
that path, and a second path member would let the command describe a file the
product does not read.

## Failures

| Case | Kind | Message |
|---|---|---|
| `--device` names no enumerated board | `channel-not-found` | names the 16-digit `hw_id` spelling it accepts (no alias, which the parser refuses) |
| the board enumerates but its control port cannot be opened | `channel-offline` | names the board and the open error |
| the exchange fails (port gone mid-read, timeout, malformed answer) | `channel-offline` | the board-facing detail |
| nothing is published (the board answered `path-unknown`) | `config-invalid` | names `/product/plugin.pkg`, says nothing is stored there, and hints `hand device provision` |
| the board answered another kind (`unsupported-method`, `invalid-params`, `malformed-frame`, `store-full`) | `channel-offline` | names the board and carries the board's text |
| the bytes break a format rule | `config-invalid` | names the path and the rule `inspect` reports |
| a daemon older than `device.read` | `ipc-unavailable` | names the method, as the other two methods already are |
| a `path` the link would refuse (`path-invalid`) | `invalid-request` | the link's own path rule, decided before any port is opened |

No kind is added. `config-invalid` is the kind `plugin check` already uses for a
document it cannot accept, so "the package this build cannot read" and "the
document this build cannot accept" read the same way to an operator. For a board
that cannot be reached, `channel-offline` is the only existing kind that says a
port this request needs is not open - the control port is that port - and no kind
describes "the board answered with an error" without inventing one.

`hand daemon stop` while a read runs keeps the shutdown rule the lifecycle spec
already states: a read completed before stopping began is answered, one still
running when the grace ends gets no answer.

## Alternatives rejected

- **Reading the file with a direct `fs.get` from the CLI.** The daemon holds the
  port; a second opener gets `EBUSY`. It would also break per-board serialization.
- **Validating the package in the CLI only.** The check compares a *built* package;
  a board file needs the same rules applied to bytes it did not produce, and the
  daemon is the only process that can obtain those bytes. The reader is shared
  library code, so the CLI holds no second implementation.
- **Writing the file back after inspection to prove it round-trips.** A read must
  not write. The provision command already compares its own read-back.
- **Reporting `size` beside `package.total_bytes`.** Under the format rules they
  are the same number; two members would be one invariant twice, and a mismatch
  could only be a bug. The read size that was actually compared is the file length
  the reader accepted.
