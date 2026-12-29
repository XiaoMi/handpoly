# Tasks

## 1. Frame ceiling

- [x] 1.1 Raise `MAX_FRAME_BYTES` in `crates/control-link/src/frame.rs` from 4096 to 4608, with the module comment stating why (a 4096-byte block plus COBS and envelope overhead), and move the existing boundary tests to the new constant. Verify: `cargo test -p hand-control-link --lib frame`
- [x] 1.2 Cover the reason for the number: a request whose data member holds 4096 bytes and whose path is 128 bytes encodes to a frame of at most 4608, while a 4097-byte data member still fits one frame (so the limit on `data` is a method rule, not a framing accident). Verify: `cargo test -p hand-control-link --lib frame::tests`

## 2. Paths and message types

- [x] 2.1 Add a path module (`crates/control-link/src/path.rs`) implementing the grammar: UTF-8 text, leading `/`, non-empty segments, no `.` or `..` segment, no trailing `/`, no NUL, at most 128 bytes, byte-exact identity. Document the rule once and cite it from the message builders. Verify: `cargo test -p hand-control-link --lib path`
- [x] 2.2 Add request and result types for `fs.put`, `fs.get`, `fs.list` and `fs.remove` to `crates/control-link/src/message.rs`: `METHOD_*` constants, constructors, `to_value`/`encode`/`decode`, result decoders, and the three new error kinds on `ErrorKind`. Keys appear in the order the spec lists them; `fs.list` without a filter omits `params`. Verify: `cargo test -p hand-control-link --lib message`

## 3. File-shaped client

- [x] 3.1 Implement `Link::put_file` and `Link::get_file`: split into blocks of at most 4096 bytes, advance `offset` from each `next_offset`, stop on `complete`, treat a blank file as one zero-length block, and check that a read returns exactly `size` bytes. Verify: `cargo test -p hand-control-link --test vectors file`
- [x] 3.2 Implement `Link::list` and `Link::remove`, validating paths before sending, accepting a listing shorter than the store's contents, and decoding entries in the order received. Verify: `cargo test -p hand-control-link --test vectors listing`
- [x] 3.3 Prove the session invariants hold across a multi-block transfer: one outstanding request at a time, monotonic ids, and a usable link after a wire error mid-file. Verify: `cargo test -p hand-control-link --test vectors transfer_keeps_the_session`

## 4. Canonical vectors

- [x] 4.1 Extend `openspec/fixtures/control-link/generate.py` with the pinned requests and results for `fs.put`, `fs.get`, `fs.list`, `fs.remove` and the `path-invalid` answer, including one `fs.put` whose data member is exactly 4096 bytes; wire them into `--write` and `--check`. Verify: `cd openspec/fixtures/control-link && /tmp/cbor-venv/bin/python generate.py --check`
- [x] 4.2 Update `openspec/fixtures/control-link/README.md`: the opening line's vector count, a sentence reading `4608-byte frame limit`, one `## <name>` section per new vector with its hex block and pinned values, and the regenerated digest table. Verify: `cd openspec/fixtures/control-link && /tmp/cbor-venv/bin/python generate.py --check > /tmp/vectors.txt && diff <(tr -s ' ' < /tmp/vectors.txt) <(grep -E '\.bin +[0-9a-f]{64}$' README.md | tr -s ' ') && grep -q 'Thirteen byte vectors' README.md && grep -q '4608-byte frame limit' README.md && test "$(grep -cE '^[0-9a-f]{20,}$' README.md)" -eq 13 && test "$(grep -c '^## .*\.bin' README.md)" -eq 13 && for v in put.req put.res get.req get.res list.req list.res remove.req remove.res path-invalid.res; do sec=$(awk -v n="## $v.bin" 'index($0,n)==1{f=1;next} f&&/^## /{exit} f' README.md); echo "$sec" | grep -qE '^[0-9a-f]{20,}$' && echo "$sec" | grep -q 'Pinned values:' || exit 1; done`
- [x] 4.3 Make the Rust vectors test compare the new fixtures byte for byte, and assert `put.req.bin` carries 4096 data bytes inside a frame of at most 4608. Verify: `cargo test -p hand-control-link --test vectors`

## 5. Documentation

- [x] 5.1 Add the transfer contract to `doc/design.md` §1.4 and §3, using these exact phrases: one signature line per method (`fs.put -> next_offset, complete`, `fs.get -> data, size, next_offset`, `fs.list -> entries (path, size)`, `fs.remove -> empty map`), the 4608 frame ceiling and the 4096-byte block, `published when its last block arrives`, `best-effort` for `fs.list`, `carries no checksum` with the host as the only judge, `byte-exact` paths with `no directories`, the six error kinds, and the compatibility rule that an older board answers `unsupported-method` and `malformed-frame`. Verify: `for s in 'fs.put' 'fs.get' 'fs.remove' 'fs.list' 'fs.put -> next_offset, complete' 'fs.get -> data, size, next_offset' 'fs.list -> entries (path, size)' 'fs.remove -> empty map' 4608 4096 'published when its last block arrives' 'best-effort' 'carries no checksum' 'byte-exact' 'no directories' 'path-invalid' 'path-unknown' 'store-full' 'unsupported-method' 'invalid-params' 'malformed-frame'; do grep -Fq "$s" doc/design.md || exit 1; done && cargo doc --workspace --no-deps --document-private-items`

## 6. Integration

- [x] 6.1 Run the whole gate and fix what it reports. Verify: `cargo test --workspace && cargo clippy --workspace --all-targets && openspec validate --all --strict`

## Workflow follow-up

- Archive the change once the project's review requirements are satisfied, and verify the archived result under `openspec/changes/archive/`.
- Bench check belongs to the next two changes: `hand-fw` must raise its receive and transmit arenas and implement the store before a board can accept a block, so a real transfer is verified there and by the `device setup` change that consumes it.
