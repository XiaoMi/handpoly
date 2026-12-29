# Proposal

## Why

The HAND control link (CDC 1) is still a stub: a 256-byte input ring, a
short-write byte API, and three independent diagnostic writes that can be torn
apart mid-line when the host stops reading. The host<->MCU RPC protocol that
will run over this interface is owned by the `hand` repository and has not
landed, so the wire format is not ours to guess — but everything underneath it
is blocking: no CBOR codec is vendored, the input ring cannot hold a 4 KiB
frame, there is no single ordered output path, and the firmware cannot report
which build it is.

This change lands exactly that layer, so the follow-up wire-format change is a
thin one that only adds framing, methods and error codes on top of a transport
that is already correct and tested.

## What Changes

- Vendor **QCBOR v1.6.1** as the `lib/qcbor` submodule and build it from a
  hand-owned source list with the strict subset of features this firmware
  accepts (no floats, no tags, no indefinite-length strings/arrays/maps, no
  break) at `-Os`.
  Nothing serializes CBOR yet; the codec is compiled and linked only.
- Grow the control-link **input ring from 256 to 4096 bytes** (plus one spare
  slot that keeps the ring's full/empty identity true) and account for every
  byte that overflow drops, instead of dropping silently.
- Replace the control-link **short-write byte API with one output serializer**:
  an output is queued whole and the next one is only started after the current
  one has been written completely, so the host never sees two outputs
  interleaved or one truncated. The three diagnostic writes in `port/core1.c`
  become calls into that single exit (their text is unchanged).
- Inject the **firmware version** at configure time from `git describe`: a
  commit reachable from a tag yields that tag's describe form (`v0.2.0`, or
  `v0.2.0-3-gabc1234` past it), a commit not reachable from any tag yields
  `0.1.0+<7-hex-sha>`, and uncommitted changes to tracked files append
  `-dirty`.
- Extend the host test suite (`tools/test_port.sh`) with the new control-link
  transport and version-derivation coverage, in the same fake-only style as the
  existing port tests.
- **BREAKING** (internal only): `hand_ctl_write()` is replaced by
  `hand_ctl_emit()`, which queues one whole output. Its only caller is
  `port/core1.c`, updated in the same change.
- Not in this change: any frame format, method set, error code or `ping`
  command — those belong to the `control-link` capability owned by the `hand`
  repository.

## Capabilities

### New Capabilities

- `control-link-transport`: the firmware-side byte transport of CDC 1 —
  input-ring capacity and overflow accounting, and the ordered whole-output
  serializer every producer must use.
- `cbor-codec`: the CBOR implementation available to firmware code — pinned
  version, accepted feature subset, and its build constraints.
- `firmware-version`: the version string the firmware carries, and how it is
  derived from the repository state at configure time.

### Modified Capabilities

- None. `device-identity` and `micropython-machine` are unaffected: no USB
  descriptor, DAP response, REPL string or diagnostic line format changes.

## Impact

- Code: new `port/ctl_link.c`/`.h` (pure C, ring + serializer) and
  `port/version.c`/`.h` (version accessor); `port/usb.c` keeps only TinyUSB
  plumbing and forwards to the new transport; `port/core1.c` switches its three
  diagnostic writes to the serializer's single exit.
- Build: new `cmake/qcbor.cmake` (source list, strict defines, `-Os`) and
  `cmake/version.cmake` (configure-time version derivation); `CMakeLists.txt`
  includes both, and the `AGENTS.md` submodule-init command gains `lib/qcbor` so
  the documented setup still produces a buildable tree. New git submodule `lib/qcbor` pinned at v1.6.1. Firmware
  flash/RAM grows by the QCBOR text QCBOR actually links plus the ring
  (4097 B) and the output queue — measured and reported during implementation.
- Dependencies: `git` must be available at configure time (already assumed by
  the build instructions in `AGENTS.md`); a build from a source tarball with no
  git metadata still configures, with the version falling back to `0.1.0+unknown`.
- Tests: `tools/test_port.sh` gains three host-only test programs (transport,
  CBOR subset, version derivation); no board, no USB, no target needed.
- Out of scope: `ping`, framing, method dispatch, host-side tooling changes.
  The `hand` repository's `openspec/specs/control-link/` and
  `openspec/fixtures/control-link/` do not exist yet; when they land, the
  follow-up change consumes them and needs no snapshot in this repository.
