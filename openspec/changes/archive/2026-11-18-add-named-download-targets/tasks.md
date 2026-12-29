# Tasks

## 1. The loader learns named targets

- [x] 1.1 Replace `Download`'s five fields with `targets: Vec<Target>` and add `Target { name: Option<String>, channel, command, image, pre_download, post_download }`; decode a legacy block into one target with `name: None`, and update the existing loader tests to read `download.targets[0]`. Verify: `cargo test -p hand-daemon --lib plugin::tests::plugin_download` passes and no test reads a removed field.

- [x] 1.2 Make `DownloadFile`'s members optional, add `targets`, and judge the shape explicitly after decoding: refuse `targets` beside any of `channel`, `command`, `image`, `pre_download` or `post_download`; refuse an empty or non-array `targets`; require `channel` and `command` only for the unnamed shape. Verify: new unit tests in `crates/daemon/src/plugin.rs` cover each of the five mixed members, `[]`, a string `targets` and an object `targets`, a non-object element reported by its index, a two-target block reported in declaration order, a targets-only block that loads, and the unchanged unnamed block.

- [x] 1.3 Validate every target with the existing member functions, require a non-empty `name` without ASCII whitespace, refuse a repeated name before per-member validation, and name the target in each refusal (its `name`, else its index). Verify: unit tests cover a duplicate name, `""`/`" "`/`"boot loader"`/a number, `app` beside `APP` as distinct, a target named like a declared channel alias (valid), a target omitting `name`, `channel` or `command`, a target with an undeclared alias, and an ignored unknown member inside a target.

- [x] 1.4 Update `plugin.rs`'s module rustdoc and the `download()` / `Download` / `Target` docs: `targets` is implemented inside the block, top-level document members stay unknown, a target inherits nothing. Verify: `RUSTDOCFLAGS="-D warnings" cargo doc -p hand-daemon --no-deps --document-private-items` exits 0 and the rendered `Download` docs describe the list rather than one block.

## 2. `hand download` selects a target

- [x] 2.1 Delete `refuse_target` and add `select_target(&Download, Option<&str>, &Path) -> Result<&Target, CliError>`: exact match for `--target`, the single target when the flag is absent, `config-invalid` listing the declared names for an unknown spelling or an absent choice among several, and `config-invalid` naming `--target` for a document whose only target is unnamed. Call it after the block loads and before `settle_image`, and update `download.rs`'s module doc to state the new order. Verify: the replaced `a_target_is_refused_before_any_request` (renamed for the unnamed case) passes and no `channel.lend` is sent.

- [x] 2.2 Add the download integration fixtures and cases: a two-target document flashed with `--target app`, a one-target document with the flag omitted, a two-target document with the flag omitted, `--target nope` (asserting the candidates appear in declaration order and no request is sent), `--target APP` against `app`, and an unknown target with an absent image path (asserting the target is named, not the image). Verify: `cargo test -p hand --test download` passes and each new case asserts the daemon's recorded requests.

- [x] 2.3 Update the CLI text: the `Download` subcommand doc, the `--target` argument doc and `target_arg`'s doc no longer say reserved or refused-until-later, and the `after_help` line describes selecting a declared target. Verify: `cargo test -p hand --test cli_shape` passes and `cargo run -q -p hand -- download --help` shows no "reserved".

## 3. The report names the target

- [x] 3.1 Add `target: Option<String>` to `DownloadResult`, render it as the third JSON member and as a text line (`-` when unnamed), and fill it from the selected target's name in `run`. Verify: `cargo test -p hand --lib output::tests::download` passes with one named and one `null` case, and the JSON member order is `dut`, `hw_id`, `target`, `channel`, `port`, `image`, hooks, `exit_code`, `stdout`, `stderr`.

- [x] 3.2 Assert the new member end to end: a named run carries `"target": "app"`, `--target` omitted on a one-target document still carries the name, and an unnamed document carries `null` in JSON and `-` in text. Verify: `cargo test -p hand --test download` passes with those assertions and no earlier assertion in the file moves.

## 4. Consumers, docs and the new refusals

- [x] 4.1 Cover the shared loader change where it already surfaces: `hand plugin check` refuses a document with a broken target (missing `command`, repeated name) naming the file, and `hand device setup` publishes the same package section types for a one-target document as for the equivalent legacy document: one manifest, one script, no image section, and target data nowhere in the package. Offsets and lengths may differ, because the manifest bytes differ. Verify: `cargo test -p hand --test plugin_check --test device_setup` passes with those cases added.

- [x] 4.2 Update `doc/design.md`: the plugin-document paragraph drops `targets` from the list of unimplemented members (replace it with a still-unimplemented name such as `images`), describes the two exclusive shapes, the complete-target rule and the name rule; the `hand download` paragraph states target selection in the precheck order and the eleventh report member, and its text-mode sentence counts nine facts instead of eight; the error-kind list still says no kind is added. Verify: `rg -n "targets" doc/design.md` shows both paragraphs, `rg -n "reserved and refused|refused until|named targets arrive with a later version|target refusal" doc/design.md` finds nothing, `rg -n "\`target\`" doc/design.md` shows the download paragraph's report list, `rg -n "nine facts" doc/design.md` shows the corrected count, and no `targets` remains in the unimplemented-member example list.

- [x] 4.3 Update `README.md`'s download bullet: `--target` selects a declared target, one target needs no flag, several do, and an unnamed document refuses the flag; note that a document declares either shape. Verify: `rg -n "target" README.md` shows the rule and `rg -n "reserved and refused|refused until" README.md` finds nothing.

## 5. Whole-suite verification

- [x] 5.1 Run the project's full gate and fix anything it reports. Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && TMPDIR=/tmp cargo test --workspace && RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items && openspec validate add-named-download-targets --strict && openspec validate --all --strict` exits 0.

- [x] 5.2 Re-read the delta spec against the code: every added and modified scenario has a matching test or an explicit note in the change, and no requirement still describes the reserved flag. Verify: `rg -n "reserved and refused|refused until|named targets arrive with a later version|target refusal" crates/daemon/src/plugin.rs crates/hand/src/download.rs crates/hand/src/cli.rs doc/design.md README.md` finds no stale download wording, and `git diff --check` is clean.

## Workflow follow-up

- Review the diff against `openspec/changes/add-named-download-targets/specs/product-plugin/spec.md` before archiving.
- Archive the change after the review requirements are satisfied, then confirm the main `product-plugin` spec carries the eleven-member report and no "named target is refused" requirement.
