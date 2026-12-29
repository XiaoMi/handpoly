# Define the plugin document

## Why

`plugin.json` is the one file a human writes to declare a product, and it is half
defined. Four members have types; nothing says what `model` means, what happens
to a repeated member name, or what the bytes around the object may be. An author
cannot tell whether `../shared/actions.py` is allowed (today it is, silently), and
a typo in an optional member is ignored without a word, because the loader is
tolerant by design and nothing else looks at the document.

That gap is cheap to close now and expensive later: the firmware is about to read
the same bytes, and a rule only one side knows is a divergence waiting to happen.

## What changes

- **The document is one UTF-8 JSON object** with no byte-order mark and nothing
  after it but whitespace, and the same member name may not appear twice in one
  object at any depth. A repeated name is `config-invalid` naming the file and the
  name.
- **Every member is given its meaning.** `version` and `model` are carried and
  reported, and no behaviour depends on either; `script` is the one file that
  travels to a board; `channels` are the host's defaults for the four channels.
  Unknown members stay ignored, at the document's level and inside a channel
  entry, so a newer document keeps loading on an older host.
- **A `script` may live outside the plugin directory.** Products may share one
  script, so an escaping relative path validates; only the file's own properties
  (regular, readable, text, self-contained imports) are checked. Nothing is
  refused for living elsewhere.
- **`hand plugin check <plugin.json> [--json]`** validates a document by exactly
  the rules the loader and the package builder apply, and reports the document
  and the package it would produce - sizes, sections, offsets - without a board,
  a port, a daemon or a written file.
- **A checked-in plugin tree** beside the canonical package vector, so the
  document that produces the pinned `plugin.pkg` is a file a person can read
  instead of a byte string inside a test.

## Impact

- `openspec/specs/product-plugin/spec.md`: two requirements completed, three added.
- `crates/daemon/src/plugin.rs`: the loader refuses a repeated member name.
- `crates/daemon/src/plugin_package.rs`: a layout accessor the check reports.
- `crates/daemon/tests/package_fixture.rs`: builds from the checked-in tree.
- `crates/daemon/src/channel/config.rs`: the entry the check reports is named.
- `crates/hand/src/{cli,lib,output}.rs` and a new `plugin check` command path,
  with `crates/hand/tests/`.
- `openspec/fixtures/plugin-package/tree/`: the pinned document and script, and
  that directory's README.
- `doc/design.md` and `README.md`.

No wire byte changes, no protocol version change, no board behaviour.

## Out of scope

Size bounds (this version sets none, and the builder refuses only a package that
overflows the version 1 field widths), the DUT
template's own duplicate handling (unchanged, last-wins), and every rule about
running a script on a board.
