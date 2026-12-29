# Tasks

## 1. Canonical fixtures

- [x] 1.1 Write `openspec/fixtures/control-link/generate.py`: it encodes the pinned values with `cbor2`, frames them as `0x00` + COBS + `0x00`, writes the five vectors with `--write`, and with `--check` compares the tree and prints each file's SHA-256 as lowercase hex, exiting non-zero on the first mismatch. — Verify: `python3 -m venv /tmp/cbor-venv && /tmp/cbor-venv/bin/pip install -q cbor2 && cd openspec/fixtures/control-link && /tmp/cbor-venv/bin/python generate.py --write && /tmp/cbor-venv/bin/python generate.py --check` exits 0 and prints five digests.
- [x] 1.2 Create the five vectors from the pinned values — `ping.req.bin` (request `id` 1, method `ping`, no `params`); `pong.res.bin` (response `id` 1, result `protocol` 0, `firmware` `0.1.0+fixture`, `hw_id` `DD8FF4B190955835`, `uptime_ms` 1234567, `reset` `power-on`, `core1_hb` 4242); `diag.ev.bin` (event `diag`, `data` `[core1] hb=4242 rx=0 rxdrop=0 drop=0 c0v=0 stk=2048`); `error.res.bin` (the answer to a `ping` request with `id` 1 whose `params` is text instead of a map: response `id` 1, error kind `invalid-params`, message `params: expected a map`); and the negative `invalid-indefinite.bin`, whose payload is the `ping` request with `method` as an indefinite-length text string. — Verify: `cd openspec/fixtures/control-link && for f in *.bin; do n=$(wc -c < "$f"); printf '%s %s ' "$f" "$n"; head -c1 "$f" | xxd -p; tail -c1 "$f" | xxd -p; done` prints five files, each starting and ending with `00` and each at most 4096 bytes.
- [x] 1.3 Write `openspec/fixtures/control-link/README.md`: each vector's full frame as lowercase hex, a byte-by-byte explanation naming the pinned values and the field layout, the `cbor2` venv and `--check` instructions, and a provenance section naming `openspec/specs/control-link/spec.md` and `openspec/fixtures/control-link/` as the only home of the definition and the fixtures — `hand-fw` reads them there in place and keeps no copy or snapshot. — Verify: `cd openspec/fixtures/control-link && python3 -c "
import pathlib,sys
readme=pathlib.Path('README.md').read_text()
missing=[p.name for p in pathlib.Path('.').glob('*.bin') if p.read_bytes().hex() not in readme]
print('missing:',missing)
sys.exit(1 if missing or len(list(pathlib.Path('.').glob('*.bin')))!=5 else 0)"` exits 0 and prints `missing: []`.
- [x] 1.4 Check the README's provenance against the spec's ownership requirement: it names both authoritative paths, it states that the firmware side reads them in place, and it claims no copy or snapshot kept elsewhere. — Verify: `cd openspec/fixtures/control-link && python3 -c "
import pathlib,re,sys
t=pathlib.Path('README.md').read_text().lower()
paths='openspec/specs/control-link/spec.md' in t and 'openspec/fixtures/control-link/' in t
ok=bool(re.search(r'reads (them|these files) (here|there|in place)',t))
bad=re.findall(r'[^.\\n]*(?:keeps? a (?:copy|snapshot)|mirror(?:s|ed)?|cop(?:y|ies) to)[^.\\n]*',t)
print('paths:',paths); print('reads-in-place:',ok); print('offending:',bad)
sys.exit(0 if paths and ok and not bad else 1)"` exits 0 with `paths: True`, `reads-in-place: True` and `offending: []`.
- [x] 1.5 Make `generate.py`'s own usage text runnable: its docstring names the interpreter that has `cbor2` (or points at the README's venv section) instead of a bare `python3 generate.py`, which fails with `ModuleNotFoundError`. — Verify: `cd openspec/fixtures/control-link && /tmp/cbor-venv/bin/python generate.py --check >/dev/null && grep -A3 -i 'usage' generate.py | grep -qE '/tmp/cbor-venv/bin/python|cbor2'` exits 0.
- [x] 1.6 Complete the COBS explanation in `openspec/fixtures/control-link/README.md`: the code-byte rule describes a block followed by `0x00`, so it must say that the last block is not followed by one in the payload. — Verify: `cd openspec/fixtures/control-link && grep -qiE 'last block[^.]*(not|no)' README.md && /tmp/cbor-venv/bin/python generate.py --check` exits 0.

## 2. Ownership statements in the documentation

- [x] 2.1 Rewrite the control-link bullet in `doc/requirements.md` §7 (line 108) so the protocol is owned here — naming `openspec/specs/control-link/spec.md` and `openspec/fixtures/control-link/` as its home and `hand-fw` as the implementer. — Verify: `grep -n 'control-link' doc/requirements.md` shows the rewritten bullet, and `! grep -n 'specified in the firmware repo' doc/requirements.md` succeeds.
- [x] 2.2 Rewrite the header sentence of `doc/design.md` (line 3) that hands the on-board RPC wire protocol to `hand-fw`, so it says the protocol is owned by this repository — naming `openspec/specs/control-link/spec.md` and `openspec/fixtures/control-link/` — and that `hand-fw` implements it while reading the definition there. — Verify: `! grep -n 'RPC wire protocol is owned by `hand-fw`' doc/design.md` succeeds and `grep -n 'wire protocol' doc/design.md` shows the rewritten sentence naming both paths.
- [x] 2.3 Restore the subject of the §7 bullet in `doc/requirements.md`: it names the control-link RPC wire protocol, not a "client", and states that the protocol is owned here — naming `openspec/specs/control-link/spec.md` and `openspec/fixtures/control-link/` as its home and `hand-fw` as the implementer. — Verify: `grep -n 'Control-link RPC wire protocol —' doc/requirements.md` shows the bullet without the word `client` and with both paths, and `! grep -n 'wire protocol client' doc/requirements.md` succeeds.

## 3. Integration

- [x] 3.1 Confirm the change is coherent end to end: the change validates strictly, the whole project validates, the fixtures still check out, and the working tree holds only this change's files. — Verify: `cd /home/huang/Work/eco/hand && python3 -m venv /tmp/cbor-venv >/dev/null 2>&1; /tmp/cbor-venv/bin/pip install -q cbor2 && openspec validate add-control-link --strict && openspec validate --all && (cd openspec/fixtures/control-link && /tmp/cbor-venv/bin/python generate.py --check) && git status --short` exits 0, and `git status --short` lists only paths under `openspec/changes/add-control-link/`, `openspec/fixtures/control-link/`, `doc/requirements.md` and `doc/design.md`.

## Workflow follow-up

- Sync the reviewed delta into `openspec/specs/control-link/spec.md` and archive the change after the human's gate-3 instruction.
- Do not commit or push without the human's explicit request.
