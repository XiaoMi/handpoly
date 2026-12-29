# Design

## Context

Motivation is in `proposal.md`; the contract is in `specs/`. What the existing
code decides for us:

- Control CDC (CDC 1) is served by `hand_ctl_poll()` on core 0 only, from the
  FreeRTOS I/O task (`src/main.c`). Nothing else may touch `tud_*`, and the
  TinyUSB background task IRQ is deliberately off, so the stack advances only
  from this pump plus pico stdio's char I/O.
- Today `port/usb.c` owns a 256-byte `ctl_ring` with `uint16_t` head/tail,
  copies bytes out of the CDC FIFO through a 256-byte stack buffer (bounded at 32
  reads per poll pass), and drops silently when full. `hand_ctl_write()` is a
  short write: it returns how many bytes it queued, so its only caller
  (`port/core1.c`, three diagnostic lines per second) can and does leave a line
  half-written.
- `hand_ctl_poll()` is bounded at 32 CDC reads per call so a saturating host
  cannot pin the I/O task. With a 4096-byte ring the drop accounting has to say
  what happens to the bytes past 4096 accepted per pass.
- `port/core1.c` writes three lines per second over CDC 1:
  `[core1] ...`, `[dap] wstk=...`, `[dap] stats ...`. Their exact text is
  parsed by `tools/test_waits.py` and `tools/test_parallel_budget.py`, which
  pin the `[core1]` field list, so their bytes must not change.
- `port/ipc.c` establishes the house pattern for a small, pure-C, host-tested
  port unit: no SDK headers, no fakes needed, compiled straight into a test.
- Build facts established while reading (all re-verified in task 1): no git tag
  exists in this repository today, so the version is the untagged form; QCBOR
  v1.6.1 is at commit `930708bb86481e88879eb1d87fd4d664f1d69503`.

## Goals / Non-Goals

**Goals:**

- One place that owns the control-link transport state (input ring, output
  queue, counters), testable on the host with no TinyUSB/SDK fakes.
- Whole-output ordering with the smallest mechanism that can actually promise
  it, and no dynamic allocation.
- A QCBOR build that cannot rot silently: the accepted subset is enforced by a
  test, not just by a define in a CMake file.
- Version derivation that is a plain script over repository state, so all four
  cases (tag, past tag, no tag, dirty) can be tested against throwaway repos.

**Non-Goals:**

- Frame boundaries on the wire: the transport delivers bytes and orders its own
  outputs; it does not know what a frame is. The follow-up change adds framing
  on top.
- Flow control toward the host, or back-pressure onto producers (blocking
  producers on a slow host is not acceptable on the I/O task).
- Any CBOR use. The codec is compiled and tested, not called by firmware code.
- A second output path for the future RPC layer: the queue API takes an opaque
  byte run, which is what an encoded frame will be.

## Decisions

### D1 — Transport lives in its own pure-C unit

`port/ctl_link.c` / `port/ctl_link.h` hold the ring, the output queue and the
counters. `port/usb.c` keeps the TinyUSB plumbing: it reads each CDC FIFO chunk
through its own `CFG_TUD_CDC_EP_BUFSIZE` buffer and pushes the whole run to the
transport, and it flushes the transport's current output through
`tud_cdc_n_write`/`tud_cdc_n_write_flush`.

Alternatives: keep everything in `usb.c` (rejected — pulling `pico/stdlib.h`
and `tusb.h` into a test is what `tools/fake_tusb` exists for, and the fake
would then have to model fifo semantics too); put it in `src/` (rejected —
`src/` is DAP application code, this is port-layer plumbing with the same
"no SDK headers" rule as `port/ipc.c`).

### D2 — Input ring: 4096 usable bytes, `uint32_t` counters

`ctl_ring[4097]`, `head`/`tail` as free-running `uint32_t` indices, index
computed with `% 4097` (the compiler turns the constant divide into a
multiply-shift). Full is `head - tail == 4096` and empty is `0`, so exactly 4096
bytes are usable and the 4097th slot never holds data. The spare slot is kept so
that the ring's modulo identity `head % N == tail % N ⇔ empty` stays true: any
later change to equality indexing then cannot silently make a full ring
indistinguishable from an empty one.

Alternatives: a 4096-slot ring with `& 4095` masking (rejected — it would give
up the spare slot and the modulo identity it preserves); a separate `count`
variable (rejected — one more piece of state to
keep consistent between the read and the push points); `uint16_t` indices with
`% 4097` (rejected — truncation at 65536 breaks the difference arithmetic).

The push API takes a byte run and returns how many bytes it accepted, so
`usb.c` keeps staging each CDC read through its
`CFG_TUD_CDC_EP_BUFSIZE` buffer and hands the whole read to the ring. The ring
drops and counts whatever does not fit — it does not decline to be filled,
because declining would push back-pressure onto the USB endpoint and leave the
input-drop counter permanently at zero. Each poll pass is bounded by the
number of staged reads it is willing to do (the existing 32), so a saturating
host still cannot pin the I/O task.

### D3 — Output side: a length-tagged arena of whole messages

The serializer keeps `tx_arena[4097]` (4096 usable bytes, free-running counting
and the same spare-slot rule as the input ring) and a
`tx_len[HAND_CTL_TX_MAX_MSG]` (16) length table with free-running `head`/`tail`
indices, all 16 slots usable.
`hand_ctl_emit(buf,len)` copies a whole message into the arena and records its
length, or drops the whole message and increments the output-drop counter when
the message does not fit or all 16 slots are taken. The flush path writes only
from the head message, consumes an output's slot only when it is fully written,
and therefore starts the next message only after the current one has been
placed in the CDC FIFO completely.

Alternatives: a byte ring of length-prefixed records (rejected — a 2-byte
header inflates the minimum and complicates "drop the whole message": a
partially written record cannot be unwound); 16 fixed 256-byte slots (rejected
— cannot carry a 4096-byte frame later); a linked list of mallocs (rejected —
no heap policy in this firmware, and the message size is bounded).

The flush is called from `hand_ctl_poll()` after the input path, once per pass,
before `tud_task()` next runs; the existing drain-until-idle loop in
`src/main.c` already guarantees another pass whenever work was done.

### D4 — `hand_ctl_write()` becomes `hand_ctl_emit()`

A "short write" API cannot express "never split a message", and there is
exactly one caller. The new contract is all-or-nothing: it returns true when the
whole output was queued. `port/usb.h` documents it, and `port/core1.c`'s three
diagnostic writes call it. The clamped lengths those blocks already compute
stay exactly as they are: `snprintf`'s return value is the length it *would*
have written, so the existing `n < sizeof buf ? n : sizeof buf - 1` clause is
what keeps the copy inside the line buffer.

Alternatives: keep `hand_ctl_write` and add a buffering wrapper (rejected —
two names for two paths is exactly the ambiguity this change removes).

### D5 — QCBOR built by a hand-owned CMake file, not `add_subdirectory`

`cmake/qcbor.cmake` declares `add_library(hand-qcbor STATIC)` over
`src/qcbor_encode.c`, `src/qcbor_decode.c`, `src/qcbor_err_to_str.c`,
`src/UsefulBuf.c`, `src/ieee754.c`, with `PUBLIC` include dir `lib/qcbor/inc`
and `PRIVATE` `lib/qcbor/src`, `-Os`, and the subset defines as `PUBLIC` so a
firmware translation unit that includes QCBOR headers sees the same subset it
was built with.

Alternatives: `add_subdirectory(lib/qcbor)` with the option cache variables set
(rejected — that also pulls QCBOR's `project()`, install/export rules, test
tree and its own `-Os`-only-for-shared-libs rule, none of which we want in a
cross build); compiling the sources straight into `hand-fw` (rejected — the
firmware target would spend its `-Os`/warning policy on vendored code, and
there is no per-target place to document the subset).

Subset, and why exactly this one
(`USEFULBUF_DISABLE_ALL_FLOAT`, `QCBOR_DISABLE_TAGS`,
`QCBOR_DISABLE_INDEFINITE_LENGTH_STRINGS`,
`QCBOR_DISABLE_INDEFINITE_LENGTH_ARRAYS`):

- `USEFULBUF_DISABLE_ALL_FLOAT` implies `QCBOR_DISABLE_FLOAT_HW_USE` and
  `QCBOR_DISABLE_PREFERRED_FLOAT`; a firmware RPC has no float payloads, and it
  removes the only external dependency QCBOR has (libm).
- `QCBOR_DISABLE_TAGS` also makes `QCBOR_DISABLE_EXP_AND_MANTISSA` moot
  (bignums and decimal fractions are tags), so that define is deliberately not
  passed: with it, upstream headers produce 13 upstream unused-function
  warnings for no gain in capability.
- `QCBOR_DISABLE_NON_INTEGER_LABELS` is deliberately *not* passed: the `hand`
  repository owns the wire format and may use text labels. Restricting labels is
  a protocol decision, not ours.
- Measured while reading: with that set, five sources compile for cortex-m33 at
  `-Os` with exactly one upstream warning (`-Wtype-limits` in
  `qcbor_err_to_str.c`), and the codec objects reference no `IEEE754_*` symbol,
  so `ieee754.c` links as an unpulled archive member.

The subset is enforced by a host test (see tasks) that compiles the same
sources with the same defines and asserts the rejections in the spec. That test
is also the only thing that notices when upstream changes a default.

### D6 — Version: one `git describe` call, one generated define

`cmake/version.cmake` is a small CMake script run at configure time that:

1. runs `git -C <src> describe --tags --dirty --abbrev=7`;
2. maps the result to the version string:
   - success (a tag is reachable): the describe text itself, `vX.Y.Z`,
     `vX.Y.Z-<n>-g<sha>`, or any other tag name, optionally with `-dirty` —
     this is the convention the `control-link` capability owns;
   - failure (no tag is reachable): `0.1.0+<sha>` from
     `git describe --always --dirty --abbrev=7`, which prints `<sha>` or
     `<sha>-dirty` — that also supplies the dirty suffix;
   - git failing altogether (no repository metadata): `0.1.0+unknown`.

One dirty predicate in both branches: `--dirty`, which ignores untracked files,
so a tagged and an untagged build can never disagree about what "dirty" means.
No tag glob and no parsing: whatever tag `git describe` picks is the version,
which is exactly what the `control-link` capability requires and leaves no
"unparseable describe result" case to handle.

`CMakeLists.txt` calls it, caches the result (`HAND_FW_VERSION` in the cache,
with a comment that a re-configure re-derives it), and passes it as
`HAND_FW_VERSION="..."` to the firmware target. `port/version.c` is a two-line
accessor returning that string, defaulting to `"0.1.0+unknown"` when the define
is absent so hostile host builds still link.

Alternatives: a generated header via `configure_file` (rejected — one string
does not justify a generated file in `build/`, and `genhdr` is MicroPython's
namespace); reformatting `git describe` output into semver build metadata
(`v0.2.0-3-gabc1234` → `0.2.0+3.gabc1234`, rejected — the tagged form is the
`control-link` capability's, and it says the describe text); a separate
`git status --porcelain` check for the untagged branch (rejected — it counts
untracked files and would disagree with `--dirty` about the same work tree);
computing it in a shell script invoked from CMake (rejected — an extra shell
dependency, and CMake already runs `git` with `OUTPUT_VARIABLE`).

Version is *not* surfaced on USB, in the DAP, on the REPL, or on the
diagnostic lines this round: those surfaces are pinned by other specs and
parsers, and the consumer is the follow-up control-link `ping` response, which
belongs to the change that owns framing.

### D7 — Tests join `tools/test_port.sh`

The new host tests follow the existing style: `-std=c11 -O2 -Wall -Wextra -Werror`
for the two compiled tests, real source, no board.
`tools/test_ctl_link.c` drives `port/ctl_link.c` directly (no fakes needed at
all); `tools/test_cbor_subset.c` compiles the real QCBOR sources with the
subset's defines and asserts what the codec accepts and rejects.
`tools/test_version.cmake` is not compiled: it creates throwaway git
repositories under a temp directory (tagged, ahead-of-tag, non-version tag, no
tag, dirty, untracked-only, non-repo) and runs `cmake/version.cmake` against
each with `cmake -P`, asserting the resulting string.

Alternatives: a Python test for the version rules (rejected — the derivation
lives in CMake and `cmake -P` is the faithful harness); one combined test binary
for transport and version (rejected — the version test needs a git work tree
per case, the transport test must not touch the filesystem).

## Risks / Trade-offs

- [The wire format that lands later needs something the subset forbids — a
  float, a tag, an indefinite-length item] → The subset is a per-target define
  set in one CMake file plus one test; relaxing it is a two-line change, and the
  test that must change with it is the reminder. The `hand` spec is the authority
  when it lands.
- [A 4096-byte output queue delays diagnostics while a slow host stalls the
  queue head] → Bounded by design: producers never block, overflow is counted,
  and the queue drains as soon as the host reads. The old behaviour lost the tail
  of a line instead, which is strictly worse for the parser that consumes it.
- [A saturating host can offer up to 32 × 256 = 8192 bytes per poll pass, of
  which at most 4096 are accepted and the rest counted as drops] → The bound per
  pass is unchanged from today; only the accounting is new. The alternative —
  reading only as much as the ring can take — would turn every drop into USB
  back-pressure and leave the drop counter permanently at zero, which is exactly
  the blind spot this change removes.
- [Version derived at configure time goes stale in a long-lived `build/`] → Same
  behaviour as any generated build input, documented at the call site; a fresh
  `cmake -B build` re-derives it.
- [Ring capacity 4097 is not a power of two, so indexing costs a multiply] →
  Measured on host and in the image; the index runs once per byte in a path
  that already does a USB FIFO copy, and the trade buys the spare slot and the
  modulo full/empty identity.

## Migration Plan

No migration: the control link has no released wire protocol yet (its previous
echo/loopback feature was removed in `2026-10-31-remove-ctl-loopback`), and the
only in-tree caller of the changed API is updated in the same change. Rollback
is reverting the change; `lib/qcbor` is a submodule and needs
`git submodule deinit` only if the change is reverted permanently.

## Open Questions

- Whether the future control-link handshake advertises the firmware version in
  a `ping` response, and in which form — the follow-up change decides when the
  `hand` `control-link` spec lands; the accessor and the derived string are all
  this change needs to provide.
- Whether the host needs the input/output drop counters over the link (rather
  than in a diagnostics line) — same owner, same follow-up.
