# Tasks

## 1. Apply the relaxation

- [x] 1.1 Replace the publish requirement and its scenarios with the relaxed
  text, and add the key-type sentence and its scenario, in the delta this change
  carries. Verify: `openspec validate clarify-fs-publish-and-map-keys --strict`.
- [x] 1.2 Say in the publishing bullet of `doc/design.md` that an in-place
  rewrite leaves the path unknown. Verify: `grep -Fq 'abandoned rewrite leaves
  the path unknown' doc/design.md && openspec validate --all --strict`.

## 2. Enforce the key rule on the host

- [x] 2.1 The host decoder in `crates/control-link/src/cbor.rs` accepts any
  `Value` as a map key today (the map arm decodes a key, checks it for a repeat,
  and stores it), so a `null`, boolean, array or map key is accepted while the
  board refuses it. Refuse such a key with the map's existing decode fault, and
  keep the repeat rule for the three label types, and add cases: a map with a
  `null` key, a `true` key and an array key each fails to decode, while text,
  integer and byte-string keys still decode. Verify:
  `cargo test -p hand-control-link`.


## 3. Evidence for both permitted outcomes

- [x] 3.1 Give the board double in `crates/control-link/tests/vectors.rs` an
  in-place mode: a rewrite invalidates the path before its first block, so a
  detach before the last block leaves `fs.get` answering `path-unknown` instead
  of the previous bytes. Keep the existing keep-the-old-copy mode and its
  assertions, and add one test per mode. Verify: `cargo test -p hand-control-link
  --test vectors`.
