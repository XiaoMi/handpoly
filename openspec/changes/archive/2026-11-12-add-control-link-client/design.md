# Design

## Context

See `proposal.md` — Why. `openspec/specs/control-link/spec.md` defines the wire protocol and
`openspec/fixtures/control-link/` pins it in four byte vectors; the board implements both, and no
host code reads them. `crates/daemon/src/discovery.rs` already projects the enumerated USB metadata
to a sorted list of `hw_id`s and deliberately discards the port names. `doc/design.md` §1.1 states
that the daemon owns all hardware access, and §1.4 places the "board control-link client" inside
`crates/daemon` — a placement this change reverses, because the command that needs it must work
with no daemon and must not add an IPC method.

## Goals / Non-Goals

**Goals:**
- One internal library crate that is the host half of the protocol, usable by the CLI now and by
  the daemon later, whose core knows only `Read` and `Write`.
- Byte equality with the canonical vectors, checked in the repository that owns them.
- One command that reads live state once, plus the two rulings its failure paths need.
- Discovery gains a port projection without gaining a second implementation.

**Non-Goals:**
- No method beyond `ping`, no board write, no firmware change, no periodic probe, no health task.
- No IPC method, no change to `device.list`, no daemon change, no channel-capture change.
- No lease interaction: the control interface is not a CH344 channel and a lease never covers it.

## Decisions

**D1 — A separate crate, `crates/control-link`, package `hand-control-link`.** The control-link
client is a protocol implementation, not a daemon concern: the CLI needs it with no daemon and no
IPC, and a daemon-side consumer will want the same code later. `doc/design.md` §1.4 stops claiming
it lives in `crates/daemon`. Alternative rejected: put it in `crates/daemon` next to discovery,
which would drag a daemon dependency (and its runtime) into a one-shot command.

**D2 — The core takes `Read + Write`.** `Link<S>` frames, encodes, writes, reads until its answer or
its budget, and holds no port type. The one seam naming `serialport` is `serial::open(port)`, which
returns `impl Read + Write` with a read timeout equal to the exchange budget. Tests build links over
`Cursor`, over a hand-written in-memory channel, and over a pair of pipes. Alternative rejected:
a trait over ports, which would add an abstraction nothing needs beyond `Read + Write`.

**D3 — One module per layer of the contract.** `cobs` frames payloads; `frame` splits a byte stream
on `0x00`, enforces the 4096-byte bound, and ignores empty frames; `cbor` implements the permitted
subset on `minicbor` and rejects indefinite lengths, tags, floats, repeated keys and trailing bytes;
`message` holds the request, response, result and error shapes with their canonical key order;
`link` is the session — ids, pairing, budget, counters; `serial` is the port seam. Each layer is
tested against the vectors and against a fault injected at that layer. Alternative rejected: one
module, which would make the strictness of each layer untestable on its own.

**D4 — The canonical vectors are read, never copied.** Byte tests load
`../../openspec/fixtures/control-link/*.bin` relative to `CARGO_MANIFEST_DIR`, and module docs name
`openspec/specs/control-link/spec.md` instead of restating the protocol. A copy would be exactly the
duplicate `Protocol ownership` forbids. Alternative rejected: `include_bytes!` of a vendored copy,
which passes the same tests while creating the second home.

**D5 — A frame that cannot be an answer is ignored and counted.** Ruling R1: a map with no `id`, an
`id` of `0`, or an event-shaped map is not a response; the client discards it, increments
`Counters::ignored`, sends nothing, and keeps waiting for its own answer. Version 0 defines no event
and no responder role for a host, so answering would invent a behaviour the board must not rely on,
and failing the exchange would blame a board for a frame the host has no use for. Alternative
rejected: treat it as `malformed-frame` and abort — it would make a future board's first event a
host failure.

**D6 — A late answer is discarded and counted.** Ruling R2: an answer whose `id` no request is
waiting for increments `Counters::stale` and changes nothing else. Ids are therefore allocated
monotonically and never reused on a link, so a late answer cannot be mistaken for a later request's
answer. A timeout already failed its request; resurrecting it would let a slow board answer a request
its caller has abandoned, and reporting it would turn a timing fact into a protocol breach.

**D7 — `reachable` means a ping result arrived.** Any other outcome — open failure, silence, a frame
fault, a wire error kind — leaves `reachable` false with an `error` string. This keeps one reading
of the field for scripts and stops a board that answers `unsupported-method` from looking healthy
while carrying no state. The error string is `"<kind>: <message>"` for wire errors and the host's
own sentence for host-side faults, two of which the spec pins: `no control port enumerated` and
`no response within 1000 ms`.

**D8 — Discovery gains `project_port_map`.** Ruling R7: one function beside `project_ports`, same
filters, returning `BTreeMap<hw_id, port_name>`; repeated reports of one `hw_id` collapse to the
smallest port name, which is what the requirement promises rather than a claim that the surviving
name is the control interface's own port, so the answer cannot depend on enumeration order. It opens nothing, so
`Discovery is independent of board control` still holds, and `reconcile` is untouched, so
`device list` gains no field. Alternative rejected: a second enumeration inside the CLI, which would
be the parallel implementation the repository forbids.

**D9 — The command connects directly.** Ruling R3: `device status` enumerates, opens the port the
projection answers for each board once, pings, closes, and renders. `doc/design.md` §1.1 gains the carve-out and records why: the
daemon exists to keep capturing channels, and a one-shot measurement would otherwise cost a new IPC
method, a lazy daemon start and a daemon lifetime bound to a command that lasts one second.

**D10 — Exit codes follow the human's ruling, and the conventions are amended.** Ruling R4: exit `0`
only when at least one board enumerated and, with `--dut`, that DUT was reachable. Three
cli-conventions requirements are modified, because each contradicts one of those two non-zero
statuses on its own: `Exit status reports success` (a completed command exits `0`), `Errors are
structured and go to stderr` (a failure owes empty stdout and a structured error object) and
`Reporting an absence is not a failure` (an answered query exits `0`). All three keep their general
rule and name the live reading as the exception, while a discovery failure and a selector matching
nothing stay ordinary failures. The stdout-and-stderr half of that exception is its own ADDED
requirement, `A live reading is not an invocation failure`, because keeping it inside the error
requirement pushes that description past the 500-character limit `openspec validate --strict`
enforces on a main spec; the sentences are the same, only their home changed.

**D11 — One status module, testable without USB.** `crates/hand/src/status.rs` holds the whole
pipeline over two closures — one returning the port map, one opening a port — so its unit tests
drive a fake enumeration and fake links and cover the reachable, unreachable, `--dut` and empty
cases with their exit codes. The integration test drives the real binary only where the host cannot
interfere: a `--dut` naming nothing, and a `--dut` naming a configured board that cannot be
enumerated. Alternative rejected: a `lib` target for the whole CLI, which would move every module
and churn files this change has no business touching.

**D12 — `--dut` resolves like the channel selector.** Ruling R5: alias first-class, `hw_id`
accepted, and a selector matching nothing fails as `channel-not-found`, the existing kind for "no
DUT matches the request", with a hint naming both spellings. No error kind is added, so no
`ErrorKind::ALL` or docs churn.

**D13 — The port opens at 115200 8N1.** Ruling R8: the board's CDC-ACM ignores the line rate and
`serialport` requires one; the read timeout equals the exchange budget so a silent board costs one
budget, not two. A configurable baud would be a setting no board reads.

**D14 — Counters stay in the library.** Ruling R11: `Counters { ignored, stale }` is library state a
test asserts; the command prints per-board failures only, because the human asked for one reading
per board and no new output surface.

## Risks / Trade-offs

- **A one-second budget on a busy host** → a board that answers slowly reports
  `no response within 1000 ms`; the budget is per link, so a caller that needs longer can raise it
  without a protocol change.
- **`--dut` on an alias whose board enumerates under a different `hw_id`** → reported unreachable
  with `no control port enumerated`, which names the actual state instead of guessing a port.
- **Direct opening races a future daemon-side control link** → today nothing else opens the control
  interface; when the daemon starts using it, this command must go through the daemon, and D9 is the
  decision to revisit.
- **Two ports for one `hw_id`** → the smallest name wins, which is deterministic but may not be the
  interface the board is listening on; enumeration reporting the same serial twice is a host
  fault, and the alternative (failing discovery) would break `device list` too.
- **The `id` space ends at 2^32-1** → this change allocates monotonically and never wraps; what a
  session does at exhaustion is deferred with the daemon-side client, which is the consumer that
  would ever get there.
- **The strict CBOR decoder is hand-written over `minicbor`** → the subset rules live in one place
  with the negative vector as the regression test; a `minicbor` feature change surfaces there.

## Open Questions

None: the two behaviours the brief left to this change are settled as D5 and D6.
