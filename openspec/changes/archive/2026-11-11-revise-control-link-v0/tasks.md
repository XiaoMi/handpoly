# Tasks

## 1. Re-pin the canonical vectors to the tightened contract

- [x] 1.1 In `openspec/fixtures/control-link/generate.py`, replace `PONG_RESULT` with the
  pinned values `protocol` 0, `firmware` `0.1.0+fixture`, `hw_id` `DD8FF4B190955835`,
  `uptime` 4296201863 and `mp_runtime` `{"heartbeat": 4242}`, in that key order. Delete
  `DIAG_DATA`, `encode_diag_event` and the `diag.ev.bin` entry of `VECTORS`, so the
  generator knows four vectors. Change nothing else in the script.
  Verify: `cd openspec/fixtures/control-link && /tmp/cbor-venv/bin/python -B -c 'import generate; print(generate.PONG_RESULT); print(list(generate.VECTORS))'` prints the five pinned values in the order above, `mp_runtime` as a map whose only key is `heartbeat`, and four vector names with no `diag.ev.bin`.

- [x] 1.2 Regenerate the tree from the new pinned values: write `pong.res.bin`, delete
  `diag.ev.bin`, and leave `ping.req.bin`, `error.res.bin` and `invalid-indefinite.bin`
  byte-identical to what they are now.
  Verify: `cd openspec/fixtures/control-link && /tmp/cbor-venv/bin/python -B generate.py --write && test ! -e diag.ev.bin && ls *.bin && sha256sum ping.req.bin error.res.bin invalid-indefinite.bin && /tmp/cbor-venv/bin/python -B generate.py --check` exits 0, lists exactly four `.bin` files with no `diag.ev.bin`, prints the untouched digests `6b5693c4…d2`, `ee85cb19…50` and `c2ff1050…69`, and `--check` ends by printing four digests.

- [x] 1.3 Rewrite `openspec/fixtures/control-link/README.md` for the new tree: four vectors
  instead of five; the `pong.res.bin` hex dump, its byte table and its size recomputed for
  the new members; the `diag.ev.bin` section and its vector row deleted; the "largest"
  sentence and the vector count updated; the digest block replaced with the new digests.
  In the reproduction section change "`--write` overwrites the five files" to four files
  and leave the rest of that section as it is. Keep the rest of the framing and encoding
  sections, and the provenance section, unchanged.
  Verify: `cd openspec/fixtures/control-link && /tmp/cbor-venv/bin/python -B -c 'import generate, pathlib, re; r = pathlib.Path("README.md").read_text(); build = generate.build(); pairs = [l.split() for l in re.search(r"Current digests:\n\n```\n(.*?)```", r, re.S).group(1).splitlines() if l.strip()]; assert pairs == [[n, generate.digest(d)] for n, d in build.items()], pairs; m = re.search(r"## pong\.res\.bin [^\n]*?(\d+) bytes\n\n```\n([0-9a-f]+)\n```", r); assert m, "pong.res.bin section"; blob = bytes.fromhex(m.group(2)); assert blob == build["pong.res.bin"], "hex dump"; assert int(m.group(1)) == len(blob), "size"; sec = r.split("## pong.res.bin", 1)[1].split("\n## ", 1)[0]; cells = re.findall(r"^\| `([0-9a-f][0-9a-f ]*)` \|", sec, re.M); assert "".join(cells).replace(" ", "") == m.group(2), "byte table"; g = re.search(r"the largest is\s+`([\w.]+)` at (\d+) bytes", r); assert g, "largest sentence"; assert g.group(1) == max(build, key=lambda n: len(build[n])), "largest name"; assert int(g.group(2)) == len(build[g.group(1)]), "largest size"' && test "$(grep -c 'Four byte vectors' README.md)" -eq 1 && test "$(grep -ci 'diag\|core1_hb\|uptime_ms' README.md)" -eq 0 && test "$(grep -c 'overwrites the four files' README.md)" -eq 1 && echo readme-ok` exits 0 and prints `readme-ok`.

- [x] 1.4 Confirm `doc/design.md` needs no edit: it names the two authoritative paths and
  states no control-link field, event or method.
  Verify: `test -z "$(git diff --stat doc/design.md)" && test "$(grep -cE 'uptime_ms|mp_runtime|core1_hb|\bdiag\b|PONG|pong' doc/design.md)" -eq 0 && echo design-untouched` exits 0 and prints `design-untouched`.

- [x] 1.5 Fix two ordinals in the `pong.res.bin` byte table that task 1.3 rewrote. The
  `uptime` value's eight bytes are `00 00 00 01 00 12 d6 87`: the row carrying `02 01`
  calls its `0x01` data byte "the third of those 8 bytes", but that byte is the fourth; the
  row carrying `1d` says the code stands where "the fourth of those 8 bytes, `0x00`" was,
  but that `0x00` is the fifth. Correct both ordinals and change nothing else in the
  README.
  Verify: `cd openspec/fixtures/control-link && test "$(grep -c 'the fourth of those 8 bytes' README.md)" -eq 1 && test "$(grep -c 'the fifth of those 8 bytes' README.md)" -eq 1 && test "$(grep -c 'the third of those 8 bytes' README.md)" -eq 0 && /tmp/cbor-venv/bin/python -B generate.py --check` exits 0 and prints four digests.
