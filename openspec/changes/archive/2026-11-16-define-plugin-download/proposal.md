# Proposal — define-plugin-download

## Why

`hand download` is the next command: it flashes an image into the board's data or code region by
driving an external programmer, through one of the bench's serial channels, with a `command` line
the product author knows best. Everything the command needs to build that line - which channel the
programmer talks over, the programmer's argv, the image path, a hook to run before and after -
belongs to the product, not to the bench, so it belongs in `plugin.json` beside `model`, `script`
and `channels`.

This change defines that block and its validation, and nothing else: no command, no port, no
request. The document is the contract a later `hand download` reads, and because it lands in
`Plugin::load`, every document consumer inherits the validation - `hand plugin check` and
`hand device setup` refuse a broken block, and a call whose local document carries a broken block
and an existing script fails where it used to ignore an unknown member - while `hand plugin check`
keeps its current output.

## What changes

- `plugin.json` accepts an optional top-level `download` object carrying `channel`, `command`, and
  optionally `image`, `pre_download` and `post_download`.
- The loader validates every member and resolves `image` against the document's directory without
  reading it, so an image that is not built yet (or that `hand download <IMAGE>` overrides) does
  not fail `plugin check` or `device setup`.
- `hand_daemon::plugin` exports `Download` and `Plugin::download()`, the read-only shape a later CLI
  orchestration consumes.
- Every malformed block fails as `config-invalid` naming the document and the reason, with no new
  error kind. `hand plugin check`'s JSON and text output do not change; `device setup` already
  treats a document failure as fatal. One command-line message moves: the sibling-import refusal now
  says a package carries the manifest and the script instead of calling the script the only file
  that travels, because an image is named by the document.
- No firmware, protocol or IPC moves. The one behaviour that follows is the refusal every document
  consumer already inherits from the loader: a `hand call` whose local document carries a broken
  block and an existing script fails `config-invalid` where it used to ignore an unknown member. The package still carries
  exactly the document and the script: an image is never a section, and the canonical 239-byte
  fixture is untouched.

## Impact

`crates/daemon/src/plugin.rs` (the `Download` type, `Plugin::download`, the validation in
`load_document`, unit tests), `crates/hand/tests/plugin_check.rs` (integration cases for the check
output and the failures), `doc/design.md` (the plugin document's member list). The delta spec adds
five requirements to `product-plugin` and modifies one, because the sentence "the only file that
travels to a board" would otherwise be false once an image travels.
