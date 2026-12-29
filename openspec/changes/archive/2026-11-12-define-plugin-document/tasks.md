# Tasks — define-plugin-document

## 1. The loader's envelope rules

- [x] 1.1 Decode a plugin document in two steps: first into a strict value tree
  whose map visitor refuses a member name repeated inside one object at any depth,
  then into the document struct. A repeated name fails as `config-invalid` naming
  the file and the name. Cover, as tests beside the loader: a repeated top-level
  member, a repeated member inside a `channels` entry, bytes after the object, a
  byte-order mark, bytes that are not UTF-8, and a document that is not one JSON
  object. Keep every existing loader message unchanged.
  Verify: `cargo test -p hand-daemon plugin`

- [x] 1.2 Accept a `script` that resolves outside the document's directory: it
  loads, and the package carries that file's bytes. Add a test that a document
  declaring `../shared/actions.py` validates and builds the package containing
  those exact bytes, and a test that a `script` naming a directory fails as
  `config-invalid` naming both the document and that path. The `Plugin::load`
  rustdoc stops saying the script must lie below the document: it resolves against
  the document's directory and may leave it.
  Verify: `cargo test -p hand-daemon plugin && ! grep -Fq "below the document" crates/daemon/src/plugin.rs`

## 2. The check command and its fixture

- [x] 2.1 Add `hand plugin check <plugin.json> [--json]`: validate the document
  through `Plugin::load`, build the package, and report `document`, `model`,
  `version`, `script` (`path`, `bytes`, `outside`), `channels` (the declared
  entries in document order) and `package` (`total_bytes`, `sections`
  with `type`, `name`, `offset`, `length`). Add a layout accessor on the package
  builder and report what it returns rather than re-deriving offsets. The command
  writes no file, opens no port and starts no daemon; a failing document prints
  nothing on stdout and exits non-zero. Tests in a new
  `crates/hand/tests/plugin_check.rs` cover: the canonical fixture document
  reporting `total_bytes` 239 with a `manifest` section at offset 40 and a
  `script` section after it, a shared script reporting `outside` true, a repeated
  member printing no stdout with the name on stderr, and the non-JSON text mode.
  Verify: `cargo test -p hand --test plugin_check`

- [x] 2.2 Check in `openspec/fixtures/plugin-package/tree/plugin.json` and
  `tree/actions.py`, byte-identical to the manifest and script `generate.py`
  pins, and make the daemon's fixture test build the canonical package from that
  tree so the pinned bytes have a readable source. That directory's `README.md` names
  both copies - the generator's pinned constants and the tree, holding the same
  bytes - and the test building from the tree rather than a temporary one. The
  package bullet in `doc/design.md` and the fixture test's own module comment drop
  "temporary plugin tree" for the same reason.
  Verify: `cargo test -p hand-daemon --test package_fixture && cargo test -p hand --test plugin_check && python3 openspec/fixtures/plugin-package/generate.py --check && ! grep -Fq "temporary plugin tree" doc/design.md openspec/fixtures/plugin-package/README.md && ! grep -Fq "temporary source tree" crates/daemon/tests/package_fixture.rs`

## 3. Documentation and the full gate

- [x] 3.1 `doc/design.md`: the product-plugin bullet now states the envelope, that
  `version` and `model` are carried and reported with no behaviour, that a `script`
  may resolve outside the document's directory, that no size bound exists this
  version, and that the check reports the package the builder produced; add a §3
  bullet for `hand plugin check` beside the other device commands. `README.md`: one
  line for `hand plugin check` under the current capabilities.
  Verify: `grep -Fq "plugin check" README.md && grep -Fq "plugin check" doc/design.md && grep -Fq "no size bound" doc/design.md`

- [x] 3.2 The whole gate on a clean tree.
  Verify: `cargo fmt --check && cargo clippy --workspace --all-targets && cargo test --workspace && openspec validate --all --strict`
