# Design

## Context

See `proposal.md` — Why. This change adds a contract and the bytes that pin it; it
adds no runtime code to this repository. Two constraints shape the approach:

- The firmware repository reads the definition and the vectors in place, so both
  must be plain files with no build step, no generation on the firmware side, and
  no copy to keep in step (spec: Protocol ownership). The two paths it reads are
  `openspec/specs/control-link/spec.md` and `openspec/fixtures/control-link/`.
- The vectors are part of the reviewed contract, so their bytes must be
  reconstructible from values a reader can check by hand, not captured from a
  running board (spec: Canonical fixtures).

## Goals / Non-Goals

Goals: committed vectors whose bytes are reproducible from pinned field values; a
README a reviewer can read without CBOR tooling; ownership statements that point
at this repository only.

Non-goals: any encoder or decoder in Rust; a daemon board-link client; a CLI
command; the chunk-stream method; anything inside `hand-fw`.

## Decisions

- **Committed binaries, script-generated.** The `.bin` files are stored in the
  tree rather than produced during a test run, because the firmware side has no
  Python test harness to call, and a live capture would pin an accident instead of
  the contract. `generate.py --write` reproduces them, `--check` compares the tree.
- **`cbor2` for encoding.** It is the one dependency, used at authoring time only;
  the README documents a venv so a reviewer without the module can follow the
  instructions. Encoding by hand would put a second, unreviewed CBOR writer in the
  repository.
- **Digest, not a diff.** `--check` prints each file's SHA-256 as lowercase hex and
  exits non-zero on the first mismatch, so a firmware-side report can quote a
  digest without shipping bytes.
- **Negative vector by construction.** `invalid-indefinite.bin` is generated with
  an indefinite-length form the spec bans, so it fails for the ruled reason and not
  by accident. It carries no expected response bytes.
- **README carries the hex.** Every vector's full frame is written out as hex next
  to a byte-by-byte explanation, so the ownership and the pinned values can be
  reviewed in the repository, and a reader can locate a fixture byte without
  opening it.
- **The fixture `firmware` value is a literal.** `pong.res.bin` pins
  `0.1.0+fixture`, which is not a build's version string. The convention constrains
  what a board reports; a vector pins bytes, so the fixture keeps the ruled value
  and the spec says why rather than deriving a value no build would print.
- **Canonical form is spec text, not a generator detail.** Map-key order and the
  shortest integer form live in the spec because both ends must encode them; a
  rule that existed only in `generate.py` would make byte equality unachievable for
  anyone who did not read the script.

## Risks / Trade-offs

- [The generator drifts from the committed bytes] → `generate.py --check` is a
  verification command of this change, not just a convenience.
- [A reviewer has no `cbor2`] → the README states the venv command and the hex of
  every frame, so no reader is blocked.
- [A future change adds a vector with a new field value and forgets the negative
  case] → the negative vector is named in the spec, so a reviewer catches it before
  a test would.
