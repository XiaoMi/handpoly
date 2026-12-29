# Tasks

## 1. The locator value in `hand_contracts`

- [x] 1.1 Replace `CanonicalChannel`'s five-variant enumeration in `host/crates/contracts/src/channel.rs` with a locator value carrying a kind and a number, parsed from `serial:<n>` or `swd:<n>` with no leading zero and a 16-bit bound, ordered numerically with every `serial:` locator before every `swd:` one, and serialized as the same text a locator has always been; verify unit tests for the accepted spellings, the malformed spellings, the order of `serial:2`, `serial:10` and `swd:0`, and an unchanged wire round-trip for every payload that carries a locator.
  Verify: `TMPDIR=/tmp cargo test -p hand-contracts --lib channel::tests` exits `0` with `test result: ok`, running unit tests covering the accepted spellings, the malformed spellings (`serial:00`, `swd:01`, `serial:`, `uart:0`, `serial:65536`), the order `serial:2 < serial:10 < swd:0`, and an unchanged wire round-trip for every payload in `channel.rs` that carries a locator.
- [x] 1.2 Move every caller of `CanonicalChannel::ALL`, `index()` and `parse()` onto the locator value; verify the workspace builds and that `rg 'CanonicalChannel::(ALL|index)' host/crates` finds nothing.
  Verify: `cargo build --workspace` exits `0` with no errors, and `rg 'CanonicalChannel::(ALL|index)' host/crates` prints nothing (exit `1`).

## 2. Channel state keyed by locator

- [x] 2.1 Key `host/crates/daemon/src/channel/attribution.rs`'s `Binding` and `host/crates/daemon/src/channel/config.rs`'s `DutChannels` by locator instead of fixed five-element arrays, keeping the bound locators the profile binds today; verify unit tests that the bound locators are unchanged and that no fixed five-element array or index lookup remains in either file.
  Verify: `TMPDIR=/tmp cargo test -p hand-daemon --lib -- channel::attribution::tests channel::config::tests` exits `0` with `test result: ok` for both modules (confirming the bound locators remain `serial:0`..`serial:3` and `swd:0`), and `rg -nU '\[[^\];]*; *(5|[A-Za-z0-9_:]*::ALL\.len\(\))\]|\.index\(\)' host/crates/daemon/src/channel/attribution.rs host/crates/daemon/src/channel/config.rs` prints nothing (exit `1`).
- [x] 2.2 Key `host/crates/daemon/src/channel/manager.rs`'s channel state by locator — one slot, worker and ring per bound locator — at binding application, listing, locator resolution, reconciliation and the worker-event path, and remove every fixed five-element array and index lookup; verify CLI tests for the bound board's channels, a `channel-not-found` that names the locators the board has, and a `channel-not-found` for a malformed locator.
  Verify: `TMPDIR=/tmp cargo test -p hand-daemon --lib channel::manager::tests`, `TMPDIR=/tmp cargo test -p hand-daemon --test serve_channel --test serve_lease`, and `TMPDIR=/tmp cargo test -p hand --test channel_commands` each exit `0` with `test result: ok`, running tests for the bound board's channels, a `channel-not-found` naming the locators the board has (for an unbound well-formed locator), and a `channel-not-found` for a malformed locator; and `rg -nU '\[[^\];]*; *(5|[A-Za-z0-9_:]*::ALL\.len\(\))\]|\.index\(\)' host/crates/daemon/src/channel/manager.rs` prints nothing (exit `1`).

## 3. Documents judged by spelling

- [x] 3.1 Judge a document's channel names by the locator spelling in `host/crates/daemon/src/plugin.rs` — a malformed spelling fails as `config-invalid` naming the file, a well-formed locator the board does not have does not — for `channels` entries and a download target's `channel`; verify one unit test per rule, including a target naming `serial:4` and a target naming `serial:00`.
  Verify: `TMPDIR=/tmp cargo test -p hand-daemon --lib plugin::tests` exits `0` with `test result: ok`, running one unit test per rule in `plugin::tests` for `channels` entries and download target `channel` values, including a `channels` entry and a target naming `serial:4` validating and a malformed spelling (including a target naming `serial:00`) failing as `config-invalid` naming the document.
- [x] 3.2 Apply the `swd:` flow-control rule to every `swd:` locator; verify a unit test that a document entry for `swd:1` declaring `flow_control` `software` fails as `config-invalid` naming the document and flow control.
  Verify: `TMPDIR=/tmp cargo test -p hand-daemon --lib plugin::tests` exits `0` with `test result: ok`, including the unit test in `plugin::tests` that a document entry for `swd:1` declaring `flow_control` `software` fails as `config-invalid` naming the document and flow control.
- [x] 3.3 Update host tests that encode the pre-change rule that a `channels` entry may name only the five fixed locators so they assert a rule this change keeps — concretely, `a_document_the_loader_refuses_reaches_no_daemon` in `host/crates/hand/tests/device_setup.rs` names a malformed locator such as `serial:00` instead of `serial:9` while keeping its exit status `1`, empty stdout, `config-invalid` naming the document and no-publish assertions; verify `device_setup` passes.
  Verify: `TMPDIR=/tmp cargo test -p hand --test device_setup` exits `0` with `test result: ok` and `0 failed`.

## 4. Wording and documentation

- [x] 4.1 Update `doc/design.md` where the product document's `channel`, the channel settings and the listing name `serial:0` through `serial:3` as the whole vocabulary; verify no paragraph still states that a locator is one of five fixed names.
  Verify: `rg -n 'Every channel exposes|sorted from `serial:0` to `serial:3`|is one of `serial:0` through `serial:3`|CanonicalChannel' doc/design.md` prints nothing (exit `1`), and inspecting `doc/design.md` confirms no paragraph still states that a locator is one of five fixed names while `git diff -- doc/design.md` shows the wording updates.

## 5. Verification of the whole change

- [x] 5.1 Run the host gates from the repository root: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` with `TMPDIR=/tmp`, and `cargo doc --workspace --no-deps --document-private-items`; verify each passes with no warning.
  Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && TMPDIR=/tmp cargo test --workspace && cargo doc --workspace --no-deps --document-private-items` exits `0` with no formatting diff, no clippy warnings, every workspace test passing (`0 failed`), and no rustdoc warnings.
- [x] 5.2 Confirm no wire change: `generate.py --check` in `openspec/fixtures/control-link` reproduces every vector and `git status --short openspec/fixtures` reports no modification; state that no firmware build and no board run were needed, because no firmware, wire or binding behavior changed.
  Verify: `uv run --with cbor2 openspec/fixtures/control-link/generate.py --check && git status --short openspec/fixtures` exits `0`, printing the sha256 digest of all 13 control-link vectors (`ping.req.bin` through `invalid-indefinite.bin`) with no `missing` or `mismatch` line, and empty output from `git status --short openspec/fixtures` (with the change report stating that no firmware build and no board run were needed).
