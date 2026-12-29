# Proposal

## Why

A product document's `channels` aliases are judged only when a board binds. The loader - `validate_manifest`, behind `hand plugin check`, `hand device setup --from`, `hand device dump` and every request that reads a local `.hand/plugin.json` - judges locator spelling and one entry per locator, while the two alias rules (unique within the document, and usable) live in the bind-time merge and run only at bind time and at package classification. A document that repeats an alias or declares an unusable one therefore passes `hand plugin check` and `hand device setup --from`, is published, and only then is the cached package classified `Invalid` and the board bound at defaults. Judging the aliases when the document is loaded refuses it where its author can fix it, before anything is published.

## What Changes

- The loader judges every rule about an entry's `alias`, per entry in document order: an alias naming `repl:0` is refused with the REPL-specific text, then an alias SHALL be usable (non-empty, no ASCII whitespace, not of the form `word:<digits>`), then unique within the document. Each failure is `config-invalid` naming the document, reusing today's messages verbatim, so the duplicate case's text is unchanged.
- `hand plugin check` and `hand device setup --from` refuse such a document before any daemon is asked; `hand device dump` refuses a published package whose manifest breaks the rules as it refuses any other manifest rule; a package published despite that is classified `Invalid`, the board binds at the built-in defaults, `hand call`, `hand download` and a lease fail as `config-invalid`, and `channel ls`, `read`, `attach` and `send` answer with the defaults and no warning.
- The bind-time merge and the setup-time judgment no longer judge anything about an entry's alias: the uniqueness check, the usability check and the alias-naming-`repl:0` refusal move to the loader; the refusal of an entry whose channel is `repl:0` stays where it is.
- The download-target resolution, the lease's alias resolution and the CLI test harness stop counting entries per alias: each looks up the one entry the loader guarantees, and the three "more than one entry ... declares" arms are deleted. This change is what makes those arms unreachable, so removing them finishes the change (the loader is the single judge; consumers trust it) rather than being unrelated cleanup.
- Specs: `product-plugin`'s `channels` requirement gains the two alias rules and their scenarios, including its own "Two entries declare the same alias"; the download-target requirement keeps its "Two entries declare the same alias" scenario verbatim - the consumer's view of the same rule, which OpenSpec 2.0.0 will not let a MODIFIED block drop - and loses the clause "even if an entry claims the refused alias".

No new error kind, no new IPC member, no firmware change, no wire change. Two accepted consequences: `{"channel":"repl:0","alias":"repl:0"}` now reports the alias text ("may not rename it") instead of the entry text, and the first-reported error of a multi-fault document may change, because the alias rules now precede the carriers cross-check and the download block. Every such failure is still `config-invalid` naming the document.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `product-plugin`: "`channels` carries channel entries" gains the two alias rules - usable, and unique within the document - judged when the document is loaded, with a scenario per rule and scenarios for `hand plugin check`, `hand device setup --from` and a published package carrying such a manifest; "The download channel names a canonical channel or an alias this document declares" drops the clause "even if an entry claims the refused alias" and otherwise stands as written.

`channel-management`, `device-management` and `skill-manual` need no delta: "A lease resolves aliases from its selected document", "Invalid configuration never blocks a command" and "An entry for the REPL channel is refused" state the behaviour without naming where it is judged and stay true; the dump already applies "every document rule that needs no script on disk"; the manual does not enumerate what `plugin check` judges about aliases.

## Impact

- Host, `host/crates/daemon/src/plugin/mod.rs`: `check_channels` judges REPL alias, usability and uniqueness per entry; `names_repl_channel`, `refuse_repl_alias` and `validate_alias` move here from `channel/config.rs` with their texts unchanged; `check_download_channel` resolves the target's alias with one `find`.
- Host, `host/crates/daemon/src/channel/config.rs`: `settings_for` loses its `aliases` map and the `validate_alias` call; `settings_for` and `judge_setup_entries` lose their alias-naming-`repl:0` branches; the entry-for-`repl:0` refusal and its tests stay.
- Host, `host/crates/daemon/src/channel/manager/mod.rs`: `document_channel` resolves a lease's alias with one `find`.
- Host, `host/crates/hand/tests/common/mod.rs`: the fixture harness's `declared_channel` likewise.
- Tests: the loader's suite (`plugin/tests.rs`) gains one focused test per rule and takes over the alias cases `channel/config.rs` built through `validate_manifest`; `plugin/tests.rs`'s two "not a usable channel alias" tests build their documents without an entry claiming the bad value; `hand/tests/plugin_check.rs`, `hand/tests/device_setup.rs` and the control suite cover the check, setup and `Invalid` classification paths.
- No new dependency; `Cargo.toml` and `Cargo.lock` do not change.
- Documentation, `doc/design.md`: the channel-settings paragraph's sentence on where alias uniqueness and the reserved spelling are judged names the document loader, since the change moves that judgment there; nothing else in the file changes.
