# Design

## Context

See `proposal.md` — Why. The relevant state, at `289163b`:

- The loader is `plugin::validate_manifest` (`host/crates/daemon/src/plugin/mod.rs:96`) and `Plugin::load` (`:108`); both run `parse_document` then `check_rest`, which calls `check_channels` (`:1108`), then the carrier checks, then the download block. `check_channels` judges locator spelling and one entry per locator and nothing about `alias`. Every failure goes through `invalid(document, detail)`, which suffixes ` in <document>`.
- The three alias rules live in `channel::config::settings_for` (`channel/config.rs:132`), per entry in document order: alias naming `repl:0` (`names_repl_channel` → `refuse_repl_alias`), usability (`validate_alias`, `:307`, two messages split on `is_reserved_channel_name`), uniqueness (the `aliases` map, `:160-171`). `judge_setup_entries` (`:212`) repeats only the `repl:0` refusals. `hand_contracts::is_usable_channel_alias` is the one usability predicate; it refuses `repl:0` (any `word:<digits>` is reserved).
- `validate_manifest`'s callers: `control::read_manifest` (`control/mod.rs:484`, the published package → `classify_package` → `settings_for`), `plugin::resolve` → `Plugin::load` (the local `.hand/plugin.json` for `call`, `download` and a lease), `hand/src/dump.rs:77` `unpack`, `plugin_check::run` and `setup::run` → `config::prepare`, and test harnesses. A board whose package fails is `CachedPackage::Invalid { reason }`, binds at `DutChannels::for_channels` defaults, and `server.rs` reports `reason` to `call`; the lease path reports `settings_conflict`.
- Three consumers re-count entries per alias with `(next, next)` and a "more than one entry … declares" arm: `check_download_channel` (`plugin/mod.rs:583-596`), `document_channel` (`channel/manager/mod.rs:2001-2026`) and the CLI fixture harness (`hand/tests/common/mod.rs:981-990`). Each receives entries that came through `validate_manifest`.
- Tests that build rule-breaking manifests through `validate_manifest` and will panic once the loader judges: `channel/config.rs` `:715` (`alias":"swd:1"`), `:732` (two `burn`), `:748` (`alias":"serial:1"`), `:637` and `:667` (`alias":"repl:0"`); `plugin/tests.rs` `:673` and `:772` build an entry claiming the target's unusable value. No fixture document and no integration test under `hand/tests/` or `daemon/tests/` carries a repeated or unusable alias today.

## Goals / Non-Goals

**Goals:**
- One judge for every rule about an entry's `alias`: the loader, at load, with today's messages and today's order (REPL → usability → uniqueness).
- Every load path refuses such a document as `config-invalid` naming the document: `plugin check`, `device setup --from`, `device dump`, the local document, the published package.
- Consumers stop re-deriving alias uniqueness; the arms this change makes unreachable are removed.

**Non-Goals:**
- No new predicate, message, error kind, IPC member, wire or firmware change.
- No change to the entry-for-`repl:0` refusal, the transport-member and flow-control judgments, the serial and buffer judgments, or `judge_setup_entries`' live-declaration judgment.
- No change to the dump, bind-at-defaults or document-command failure paths themselves: they already do the right thing with a refused manifest.

## Decisions

- **D1 — `check_channels` is the judge, per entry in document order.** Inside its existing loop, after the locator rules, judge the entry's `alias` in today's `settings_for` order: `names_repl_channel` → `is_usable_channel_alias` (the two `validate_alias` texts, split on `is_reserved_channel_name` exactly as today) → the alias map. The duplicate text uses the raw `entry.channel` strings as `{previous}` and the current entry, byte-identical to `settings_for`'s. Every failure is `invalid(document, …)`, so it names the document the caller passed. Alternative rejected: a second pass after the locator loop — it would reorder which fault a multi-fault document reports for no gain. Consequence: alias faults now precede the carrier cross-check and the download block (`check_rest` order), an accepted change.

- **D2 — The REPL alias is judged by the loader first, with the REPL text (ruling, option c).** A bare usability judgment would refuse `alias: "repl:0"` with the generic reserved text and leave `refuse_repl_alias` unreachable. So `names_repl_channel` and `refuse_repl_alias` move from `channel/config.rs` to `plugin/mod.rs` (the text is unchanged; `REPL_CHANNEL` stays in `config.rs`), their calls in `settings_for` and `judge_setup_entries` are deleted, and `check_channels` calls `refuse_repl_alias` before the two alias rules. `refuse_repl_channel` (an entry whose channel is `repl:0`) and its tests stay in `config.rs`. Accepted consequence: `{"channel":"repl:0","alias":"repl:0"}` now reports the alias text ("may not rename it") where `settings_for` reported the entry text.

- **D3 — `settings_for` after the move.** It keeps the locator re-parse, `refuse_repl_channel`, `judge_members`/`judge_flow_control`, `serial_settings` and `buffer_bytes`, and still stores `alias` in `ChannelSettings`; it loses the `aliases` map, the `validate_alias` call and the REPL-alias branch. `DutChannels::resolve_alias` already uses one `find`; the loader now guarantees it matches at most one entry. `judge_setup_entries` loses only its REPL-alias branch.

- **D4 — Consumers trust the loader (ruling; this change is what makes the arms unreachable, so removing them finishes the change).** `check_download_channel`, `document_channel` and the fixture harness's `declared_channel` replace `(next, next)` with one `find` on the entry whose `alias` equals the name and delete the "more than one entry … declares" arm and message. Everything else stays verbatim: the canonical-locator parse step first; in `check_download_channel` the target-value usability step (`!is_usable_channel_alias(channel)` → "not a usable channel alias", which judges the value the target names and stays reachable) and the `(None, _)` message; in `document_channel` the found-entry body including its pre-existing `entry.channel` parse guard (out of scope, not simplified) and the `channel-not-found` message.

- **D5 — Each path's refusal comes from the loader.** `plugin check` (`Plugin::load`) and `device setup --from` (`prepare` → `Plugin::load`) fail in the CLI before any daemon is asked. `device dump` fails in `unpack`'s `validate_manifest` like any manifest rule (Q3: no exception): `refused` prefixes the package path and the loader's text names the dump directory's `plugin.json`. A published package fails in `read_manifest`, so `classify_package` stores `Invalid { reason }` with the loader's text: for the duplicate case it is the same bytes as today, because `readable(Path::new(PACKAGE_PATH))` renders `/product/plugin.pkg` as `file.display()` does. `device_provision` already skips `judge_setup_entries` when `read_manifest` fails; the CLI's `prepare` is what refuses a source document. A local `.hand/plugin.json` fails in `plugin::resolve` → `Plugin::load`, so `call`, `download` and a lease fail as `config-invalid` naming the document while `ls`/`read`/`attach`/`send` keep the cached package or defaults with no warning (Q4; `product-plugin` "A plugin failure degrades at load and fails at install" and `channel-management` "Invalid configuration never blocks a command" already state it).

- **D6 — Tests move with the judgment.** One focused test per rule in `plugin/tests.rs` (REPL alias, each usability message, uniqueness), each asserting the kind, the named alias, the named channel(s) and the document path through `Plugin::load`. The `config.rs` blocks `:637`, `:667`, `:715`, `:732` (duplicate part) and `:748` move there; `:732`'s zero-baud-rate and `None`-defaults assertions stay in `config.rs`. `plugin/tests.rs` `:673` and `:772` build their documents without an entry claiming the bad value. Integration: `hand/tests/plugin_check.rs` and `device_setup.rs` (`a_document_the_loader_refuses_reaches_no_daemon`) take the two broken documents; the control suite classifies a raw package whose manifest repeats an alias and asserts the stored reason carries the duplicate text and `/product/plugin.pkg`. No existing integration test publishes such a package, so none changes; the bind-at-defaults and document-command failures stay covered by the existing `Invalid`-package tests (`channel/manager/tests/binding.rs`, `daemon/tests/serve_control/call.rs`).

- **D7 — Spec adaptation (lead's ruling under Q2; the human may veto before Gate 1).** OpenSpec 2.0.0 refuses a MODIFIED block that omits a scenario the main spec carries, so the duplicate scenario cannot move out of the download-target requirement in one change. The `channels` requirement gains its own "Two entries declare the same alias" (the loader's judgment: names the document, the alias and both channels); the download-target requirement keeps its scenario verbatim as the consumer's view of the same rule, and only drops the clause "even if an entry claims the refused alias". No REMOVED+ADDED, no direct main-spec edit.

## Risks / Trade-offs

- [A document that today passes `plugin check` and setup with a repeated or unusable alias now fails both] → That is the goal; the package it published was already classified `Invalid` and the board bound at defaults. The messages are the ones users already saw at bind time.
- [The first-reported error of a multi-fault document may change] → Accepted by the alignment; every such failure is still `config-invalid` naming the document, and no spec pins inter-rule order for the loader.
- [`{"channel":"repl:0","alias":"repl:0"}` reports the alias text instead of the entry text] → Accepted; both texts name `repl:0` and the document, as `channel-management` "An entry for the REPL channel is refused" requires.
- [`resolve_alias`, `check_download_channel` and `document_channel` rely on the loader's uniqueness guarantee, and `Manifest`'s fields are public] → Every production `Manifest` comes from `validate_manifest`; every test harness builds through it; the guarantee has its own focused test.
- [`device_provision` over IPC with raw bytes still publishes a package whose manifest breaks the rules] → Unchanged behaviour for every manifest rule; the board classifies it `Invalid` and binds at defaults, which the `channels` requirement's published-package scenario states.

## Migration Plan

Host-only; no persisted state, wire or firmware change. Ship with the daemon and CLI together (same crate workspace). Rollback is a revert of the commit; a package published meanwhile is classified by whichever loader is running, with no data at rest.

## Open Questions

None. The REPL alias, the three counting sites and the OpenSpec scenario constraint were settled by the lead (recorded in D2, D4 and D7) and are subject to the human's veto before Gate 1.
