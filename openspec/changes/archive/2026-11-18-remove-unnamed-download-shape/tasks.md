# Tasks

## 1. The loader knows one shape

- [x] 1.1 Remove the unnamed shape's five fields from `DownloadFile` (keep only `targets` as the read value via `Present`) and delete the exclusivity check: block-level `channel`, `command`, `image`, `pre_download` and `post_download` become unknown members, ignored by the block's existing rule. Require a non-empty `targets`. Verify: unit tests cover a block with no `targets` (fails naming `targets`), a block whose only members are the old five (same failure), `targets` beside an ignored block-level member (validates), and a still-ignored unknown member such as `transport`.

- [x] 1.2 Make `Target.name` a required `String` and keep the per-element decode, so a missing, `null` or non-string name still fails naming the document and that target by name or index. Verify: the duplicate-name, malformed-name and case-sensitivity tests pass unchanged, and a target omitting `name` fails with a message naming the target.

- [x] 1.3 Convert the loader's fixtures: the raw-block helper stays as `download_block_document` for block-level cases, and a new `target_document` wraps the body it is given as one element of `targets` named `main`; assertions read `download.targets[0]`. Verify: `TMPDIR=/tmp cargo test -p hand-daemon --lib plugin::tests` passes with the same behavior coverage plus the single-shape tests.

- [x] 1.4 Update `plugin.rs`'s module docs, `Download` and `Target` docs: one shape, every target named, other block-level members ignored. Verify: `RUSTDOCFLAGS="-D warnings" cargo doc -p hand-daemon --no-deps --document-private-items` exits 0 and the rendered docs no longer describe an unnamed download.


- [x] 1.5 Remove the decode-failure machinery the single shape made unreachable: with `DownloadFile` reduced to `targets: Present`, decoding the block object cannot fail, so the `Err` arm's re-read through `PositionedDownload`, the struct itself and `check_download`'s `text` parameter (and its callers' argument) are dead. Restructure the decode so no failure path remains, and update `check_download`'s rustdoc accordingly. Verify: `rg -n "PositionedDownload" crates/daemon/src/plugin.rs` prints nothing; `TMPDIR=/tmp cargo test -p hand-daemon --lib plugin::tests` passes; then the full gate `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && TMPDIR=/tmp cargo test --workspace && RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items && openspec validate remove-unnamed-download-shape --strict && openspec validate --all --strict` exits 0.

## 2. The command selects and reports one target

- [x] 2.1 Remove the unnamed-document branch from `select_target` and its message, keeping exact match, the single-target default, the several-target refusal and the unknown-spelling refusal, in the same position before the image. Verify: `TMPDIR=/tmp cargo test -p hand --test download` passes with the explicit, one-target, several-target, unknown and case-sensitivity cases, and the old unnamed-refusal test is deleted.

- [x] 2.2 Make `DownloadResult.target` a `String` and render it always, in JSON third and in text as a name; text mode keeps `-` only for a skipped hook. Verify: `TMPDIR=/tmp cargo test -p hand --lib output::tests::download` passes with eleven members, `"target": "app"` in JSON and `target: app` in text, and no `null` or `-` target case remains.

- [x] 2.3 Convert the command's fixtures: `bench` wraps its command as one target named `main` (call sites unchanged) and inline fixtures go through a `one_target` helper; cases that asserted a target-less report or the unnamed refusal are updated. Verify: `TMPDIR=/tmp cargo test -p hand --test download` passes with the same number of behavior cases minus the removed one.

- [x] 2.4 Update `cli.rs`: the `Download` subcommand doc, the `--target` argument doc and `target_arg`'s doc describe the one shape; no text mentions an unnamed document. Verify: `cargo test -p hand --test cli_shape` passes and `cargo run -q -p hand -- download --help | grep -ci unnamed` prints `0`.

- [x] 2.5 Add the missing end-to-end case for the command the requirement names: beside the existing loader-refusal propagation test in `crates/hand/tests/download.rs`, a document whose `download` block declares no `targets` fails `hand download` as `config-invalid` naming the document and `targets`, with no request sent. Verify: `TMPDIR=/tmp cargo test -p hand --test download` passes with the new case present.

## 3. Consumers, docs and the gate

- [x] 3.1 Pin the single shape where it surfaces: `hand plugin check` refuses a `download` block without `targets` naming the document, and `hand device setup` publishes nothing for it. Verify: `TMPDIR=/tmp cargo test -p hand --test plugin_check --test device_setup` passes with those cases present.

- [x] 3.2 Update `doc/design.md`: the plugin-document paragraph states `targets` as the only shape and drops the exclusivity sentence; the `hand download` paragraph drops the unnamed-document clause. Verify: `rg -ni "unnamed" doc/design.md` finds nothing in those paragraphs, `rg -n "targets" doc/design.md` shows both, and `rg -n "reserved and refused|refused until|target refusal" doc/design.md` still finds nothing.

- [x] 3.3 Update `README.md`'s download bullet: `targets` is the one shape; no migration or breaking note. Verify: `rg -ni "unnamed" README.md` prints nothing for the download bullet.

- [x] 3.4 Run the project's full gate and fix anything the change owns. Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && TMPDIR=/tmp cargo test --workspace && RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items && openspec validate remove-unnamed-download-shape --strict && openspec validate --all --strict` exits 0.

- [x] 3.5 Close the review nits in the tests: fix the assertion-message grammar at `crates/hand/tests/download.rs` ("the target's name reach the text report" -> "reaches"), and de-duplicate the no-`targets` case in `crates/hand/tests/plugin_check.rs` (the dedicated `a_download_block_without_targets_fails_the_check` and the case inside `a_broken_download_block_fails_both_modes`) without losing any assertion either one makes (both modes, message, no daemon). Verify: `TMPDIR=/tmp cargo test -p hand --test download --test plugin_check` passes; then the full gate `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && TMPDIR=/tmp cargo test --workspace && RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items && openspec validate remove-unnamed-download-shape --strict && openspec validate --all --strict` exits 0.

## Workflow follow-up

- Review the delta against the main `product-plugin` spec before archive: the four removed requirements must have replacements that keep every still-true scenario.
- Archive the change, then confirm the main spec has no requirement describing an unnamed download.
