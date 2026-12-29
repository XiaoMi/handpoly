# Design — define-plugin-document

## Context

`hand` owns the document, the package bytes and the host tooling; the board reads
those bytes through a decoder owned by the separate `hand-fw` change. Everything
here is host-side and observable without hardware.

## Decisions

### The envelope is refused by the loader, not by a second parser

The loader already reads the document with `serde_json`. `serde_json` accepts a
repeated member name and keeps the last value, so the requirement cannot be met by
the struct decode alone. The document is decoded in two steps: first into a strict
value tree whose map visitor refuses a repeated name at any depth, then from that
tree into the document struct. One parse of the file, one place that refuses, and
every consumer of `Plugin::load` - the template resolver, the channel loader,
`device setup`, `device provision`, `plugin check` - inherits the rule.

Consequence to keep in mind: the DUT template resolver is untouched and keeps
last-wins, and so do the DUT files. Those documents are host configuration, not
product content, and widening this change to them would alter `device setup`
behaviour with no ruling behind it.

### A script outside the plugin directory is allowed and reported

The human ruled that a shared script directory is legitimate. So the path rule is
one-directional: relative to the document, and able to leave it. The loader already
resolves `script` against the document's directory and already refuses an absolute
path. The self-contained rule is unchanged and judges imports against the script's own
directory wherever that is, so a script shipping beside a helper module is refused
whether it sits next to its document or in a shared directory; what travels is the one
file. The loader's rustdoc says the file must lie "below the document", which the
ruling makes false, so it names the document's directory without requiring
containment.

`plugin check` reports `script.outside` so an author can see that the package carries
bytes from elsewhere; nothing fails because of it.

### No size bound this version

The firmware decoder's memory budget is not decided, so any number here would be a
guess that later has to change. The builder therefore sets no manifest or script
bound; it still refuses a package whose header or offsets overflow the version 1
field widths, and the other size failure known today is the board's `store-full` at
provisioning time. This is
deferred, not forgotten: when the board decoder lands, a manifest and script bound
belong in this capability, and the check reports the sizes that make the bound
reviewable.

### The check reuses the loader and the builder

`hand plugin check` calls `Plugin::load`, then the package builder, and reports what
the builder produced rather than re-deriving the layout. A layout function on the
builder returns the sections it wrote, so the reported offsets cannot drift from the
bytes. The command lives in the CLI's own tree, needs no daemon IPC, no contracts
message and no new error kind: `config-invalid` already carries the operator's next
step.

### The canonical fixture gains a readable tree

`openspec/fixtures/plugin-package/` pins the package bytes. The same directory gains
`tree/plugin.json` and `tree/actions.py`, byte-identical to the pinned manifest and
script, so the check can be pointed at a real document and the daemon's fixture test
builds from files a person can diff. `generate.py --check` keeps reproducing
`plugin.pkg` from its own pinned constants; the tree holds those same bytes as
files, and the daemon's fixture test builds the package from them.

## Risks

| Risk | Handling |
|---|---|
| A stricter loader breaks a document that used to load (repeated member) | That document was already ambiguous; the failure names the member, and no repository fixture repeats one. The full workspace test run proves the existing corpus still loads. |
| Two-step decoding changes error messages | The struct decode keeps its messages; the strict tree only adds the repeated-name failure, whose wording names the member. |
| `channels` in the check reports the loader's entries, not merged defaults | Deliberate: merging needs a DUT context, and the check answers about one document. |
