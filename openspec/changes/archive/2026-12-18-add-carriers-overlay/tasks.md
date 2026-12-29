# Tasks

## 1. The `carriers` member in the document

- [x] 1.1 Add `carriers` to the document shape, the validated `Plugin` and the host-independent `Manifest` in `host/crates/daemon/src/plugin.rs`, with a strict check that refuses an unknown member, a wrong type, a value that is not a channel locator, a duplicate channel, a `self` kind and a zero or board-owned vendor or product id, each as `config-invalid` naming the file; one unit test per rule and that an unknown member outside `carriers` is still ignored. Verify: `TMPDIR=/tmp cargo test -p hand-daemon --lib plugin::tests::plugin_carriers_follow_the_document_rules`.
- [x] 1.2 Keep `carriers` out of channel settings: a unit test that a document whose `carriers` entry names a channel contributes no serial setting and no alias, and that `channel/config.rs` is unchanged in behavior. Verify: `TMPDIR=/tmp cargo test -p hand-daemon --lib plugin::tests::plugin_carriers_follow_the_document_rules` (the case `a carrier declares no channel setting` runs there) and `git diff --quiet -- host/crates/daemon/src/channel/config.rs`.
- [x] 1.3 Publish the document unchanged through `hand device setup` and round-trip it through `hand device dump`; a test that the dumped `plugin.json` carries the `carriers` member byte for byte. Verify: `TMPDIR=/tmp cargo test -p hand --lib unpack_round_trips_a_carriers_document_byte_for_byte`.

## 2. The overlay merge

- [x] 2.1 Implement the sparse merge in the daemon: an entry adds a channel the baseline lacks, an entry for a baseline channel may add only a serial, an entry that differs in vendor, product or interface fails as `config-invalid` naming the document, and a board with no valid package has no overlay; one unit test per rule. Verify: `TMPDIR=/tmp cargo test -p hand-daemon --lib channel::attribution::tests::overlay`.
- [x] 2.2 Make a publish whose read-back agrees re-bind on the next attempt without a restart, replug or new session; a unit test that publishing an overlay binds the added channel on the next attempt and publishing a document without `carriers` restores the baseline. Verify: `TMPDIR=/tmp cargo test -p hand-daemon --lib manager_applies_the_published_overlay`.

## 3. Wording and documentation

- [x] 3.1 Update the skill manual in `host/crates/hand/src/skill.md`: a product document declares the devices attached to a board in its `carriers` member, what that member may add, and that `hand device setup` publishes it; the manual test asserts the carriers wording as a drift guard, and the manual names `carriers` and `hand device setup`. Verify: `TMPDIR=/tmp cargo test -p hand --test skill_manual`.
- [x] 3.2 Update `doc/design.md`'s product-document paragraph with the `carriers` member and the sparse-patch rules; no paragraph describes a device attached to a board as part of the board. Verify: `grep -n carrier doc/design.md`.

## 4. Verification of the whole change

- [x] 4.1 Run the host gates from the repository root: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` with `TMPDIR=/tmp`, and `cargo doc --workspace --no-deps --document-private-items`; each passes with no warning. Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && TMPDIR=/tmp cargo test --workspace && cargo doc --workspace --no-deps --document-private-items`.
- [x] 4.2 State in the change report that the overlay was verified by host tests only: no firmware build was needed and no board with an attached device was exercised, so an overlay's behavior on a board stays unverified. Recorded: host tests only; the only available hardware is a Pico 2 control board, so no board exercise was attempted.
