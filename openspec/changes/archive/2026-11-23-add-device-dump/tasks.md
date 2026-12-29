# Tasks

## 1. `device.read` takes a selector

- [x] 1.1 In `crates/contracts/src/device.rs` make `DeviceReadParams` `{ device: Option<String>, path: String }`
      with `#[serde(deny_unknown_fields)]`, `device` omitted when absent, and update its doc comment and the
      `device_read_shapes_are_exact` case: `{path}` alone serializes without a `device` member, a present selector
      serializes as `{"device":..,"path":..}`, and `{hw_id, path}` fails to decode. No other shape changes.
      Verify: `cargo test -p hand-contracts device_read`

- [x] 1.2 In `crates/daemon/src/server.rs` make `device_read` take `selector: Option<&str>`, resolve it with
      `bench.select(selector)?` on the bench read it already performs, and read on the selected board's `hw_id`
      and port; retire `READ_HW_ID_HINT`. In `crates/daemon/tests/serve_control.rs` send `device` in every read
      case, keep `device_read_rejects_a_board_with_no_control_port` asserting the kind, the hardware ID in the
      message and that no port opened while it takes the selector rule's message and hint, and add exactly two
      cases: `device_read_without_a_selector_reads_the_only_board` (the answer carries that board's `hw_id`, one
      `get` on its fake) and `device_read_refuses_the_retired_hw_id_member` (`{hw_id, path}` answers
      `invalid-request` with code `-32600` and the fake records no open).
      Verify: `cargo test -p hand-daemon --test serve_control device_read`

## 2. The manifest rules without a script on disk

- [x] 2.1 In `crates/daemon/src/plugin.rs` split `load_document` into `parse_document(document, text) ->
      ParsedDocument` (strict tree, one object, shape, `version`/`model`, `script` not absolute, joined script
      path) and `check_rest(document, directory, &ParsedDocument)` (channel entries, then `download`), calling
      them in the present order - parse, read script, sibling import, `check_rest` - so no existing test or
      message changes; add public `Manifest { version, model, script (as declared), channels, download }` and
      `validate_manifest(document, text) -> Result<Manifest, DiscoveryError>` as the two halves in sequence, with
      rustdoc stating which loader rules it does not apply and why. Add exactly one unit test,
      `validate_manifest_needs_no_script_on_disk`: a manifest whose script file does not exist validates and
      reports the declared `script`.
      Verify: `cargo test -p hand-daemon --lib plugin`

## 3. `plugin info` sends the selector

- [x] 3.1 In `crates/hand/src/plugin_info.rs` send `device: Some(hw_id)` in place of `hw_id`, keeping the
      16-hex parser and every failure path; in `crates/hand/tests/plugin_info.rs` assert the request body is
      `{"device": HW_ID, "path": "/product/plugin.pkg"}`. No new case.
      Verify: `cargo test -p hand --test plugin_info`

## 4. The command

- [x] 4.1 Add `crates/hand/src/dump.rs` (and `pub mod dump;` in `lib.rs`) with the pure half of design D1/D5/D6:
      `contained(dir, declared) -> Result<PathBuf, DiscoveryError>` refusing `Prefix`, `RootDir`, `ParentDir`,
      `CurDir`, an empty path and a target whose last component is `plugin.json` under ASCII case folding, each
      refusal naming the declared `script`; `unpack(bytes, dir) -> Result<Unpacked, DiscoveryError>` running
      `inspect`, slicing the type-1 and type-2 sections, `validate_manifest` with `<DIR>/plugin.json` as the
      document, `str::from_utf8` on the script section and `contained`, wrapping every refusal as
      `cannot dump /product/plugin.pkg from board ..` only where the board is known. Make `plugin_check::absolute`
      `pub(crate)`. Unit tests: the `contained` table of design D11 as one test, and the non-UTF-8 script section
      as one test.
      Verify: `cargo test -p hand --lib dump`

- [x] 4.2 Add `DumpResult { hw_id, path, directory, document, script, size }` and `output::device_dump` /
      `device_dump_to` rendering the six members in that order as one object or as indented `name: value` lines,
      with one unit test covering both modes; add `DeviceCommand::Dump { to: PathBuf, device: Option<String>
      (board_selector_arg), force: bool, json: bool }` to `cli.rs` with a doc comment stating the order and the
      overwrite rule, dispatch it to `dump::run(&to, device.as_deref(), force, json)`, and name `dump` in the
      `after_help` Device list.
      Verify: `cargo test -p hand --lib output`

- [x] 4.3 In `crates/hand/src/dump.rs` implement `run(to, device, force, json)` in design D2's order: the `--to`
      check before any endpoint, `device_endpoint()` and one `device.read {device?, path: "/product/plugin.pkg"}`
      with the daemon's failure forwarded, `unpack`, the overwrite check (`<DIR>/plugin.json` or the script target
      existing without `--force` is `config-invalid` naming the file with a `--force` hint),
      `create_dir_all(script.parent())`, write the script, write `plugin.json`, then render; a write failure is
      `config-invalid` naming the path and the OS error.
      Verify: `cargo test -p hand --test device_dump`

- [x] 4.4 Add `crates/hand/tests/device_dump.rs` on the stand-in daemon with exactly the seven cases of design
      D11: canonical package without `--device` (two byte-identical files, exactly one `device.read` whose body is
      `{"path": "/product/plugin.pkg"}`, the six-member object with absolute paths and `size` 239, `plugin check
      <DIR>/plugin.json --json` exits 0 with `total_bytes` 239, and `plugin_package::build(Plugin::load(..))`
      equals the board bytes); `--device front-lock` forwarded verbatim with the answer's `hw_id` reported;
      `--to` a regular file refused with no request; an existing manifest refused without `--force` and replaced
      with it; `../shared/actions.py` refused with `<DIR>` not created; a repeated `model` refused with nothing
      written; a forwarded `path-unknown` failure keeping its hint with stdout empty and `<DIR>` not created.
      No case beyond these seven in this task; task 4.6 adds two more to the same file.
      Verify: `cargo test -p hand --test device_dump`

- [x] 4.5 In `crates/hand/tests/cli_shape.rs` extend the pinned `hand device` subcommand set in
      `device_commands_are_list_setup_and_status` to `["list", "setup", "dump", "status"]` (declaration order),
      and update that test's doc comment and assertion message from "three" to "four". No new test function and
      no flag pins: the seven `device_dump` cases already exercise every flag.
      Verify: `cargo test -p hand --test cli_shape device_commands`

- [x] 4.6 Add the two cases the first budget missed, both of them behaviours the delta spec states: a package
      whose manifest declares `script` `bin/actions.py` writes `out/bin/actions.py` with the section bytes and
      reports `script` as `<DIR>/bin/actions.py` (the only case that exercises `create_dir_all(script.parent())`
      for a nested target and the "A nested path is accepted" report); and with `--force`, a dump whose
      `<DIR>/plugin.json` cannot be written - create that path as a directory before the run - fails as
      `config-invalid` naming it, with the complete script already written and no extra entry in `<DIR>` (the
      only case that exercises either `write_failure` arm and the manifest-written-last ordering).
      Verify: `cargo test -p hand --test device_dump`

- [x] 4.7 Five small corrections, no new test function. Two intended changes: the parser rule design D2 step 0
      records (an empty or all-blank `--to` is refused, the shape `image_arg` has) and a message generalisation in
      `plugin_check::absolute` so the dump's caller is not told about a "document". Plus: pin `device dump`
      without `--to` and `device dump --to ""` in `cli_shape.rs`'s existing malformed-invocation list; assert in `tests/device_dump.rs`'s canonical case that
      `device.read` is the complete set of board methods the stand-in received, so "the board is only read" is
      literal; rename `cli_shape::device_commands_are_list_setup_and_status` to
      `device_commands_are_list_setup_dump_and_status` to match the four it pins; align the stand-in payload in
      `tests/plugin_info.rs` with what the daemon now emits (the selector rule's message and the
      `--device <alias or hw_id>` hint, not the retired hardware-ID-only text); and generalise
      `plugin_check::absolute`'s failure message so a caller passing a directory is not told about a "document".
      Verify: `cargo test -p hand --test cli_shape --test device_dump --test plugin_info`

## 5. Documentation

- [x] 5.1 In `crates/hand/src/skill.md` add `device dump` to the lazy-start set and one paragraph to the Device
      section (arguments, alias-or-hw_id selector, what is validated before writing, the `--force` rule, the
      byte-for-byte guarantee, the shared-script limit); add `"device dump"` to `LAZY_START` in
      `crates/hand/tests/skill_manual.rs`; add one capability bullet to `README.md` and one paragraph to
      `doc/design.md` §3 beside `plugin info`'s, both stating the read goes over the held session, that nothing is
      written to the board or executed, the validation set and the path limit.
      Verify: `cargo test -p hand --test skill_manual --test windows_skill && git grep -n "device dump" -- README.md doc/design.md crates/hand/src/skill.md`

- [x] 5.2 Add the alias-precedence sentence design D3 records to `doc/design.md` §3's `plugin info` paragraph,
      so the host documentation states that `device.read` resolves a configured alias before an enumerated
      `hw_id` for every caller, `plugin info` included.
      Verify: `git grep -n "alias" -- doc/design.md` and read the §3 `plugin info` paragraph.

## 6. Whole-workspace gates

- [x] 6.1 Native Windows, from the repository root on the finished snapshot:
      `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo doc --workspace --no-deps --document-private-items`
      - report the exit status of each command.
      Verify: the four commands above, each exiting 0.

- [x] 6.2 Native Linux on `legend` (run by the lead, not the coder): the working tree as a patch applied on an
      archive of `085cf6e` under `~/hand-verify/add-device-dump` with its own `CARGO_TARGET_DIR` and
      `TMPDIR=/tmp`, then the same four commands; the report names the host, the patch's file list and each
      command's outcome. macOS stays not verified.
      Verify: the four commands above on `legend`, each exiting 0.
