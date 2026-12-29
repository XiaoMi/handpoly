# Tasks

## 1. Package builder

- [x] 1.1 Add `crates/daemon/src/plugin_package.rs` and expose it from `crates/daemon/src/lib.rs`: define the little-endian `HPKG` v1 header, 12-byte `{type, offset, length}` entries, section types `1`/`2`, and `build(&Plugin) -> Result<Vec<u8>, DiscoveryError>` that reads the exact document and script bytes, computes 4-byte-aligned offsets, rejects a source or layout that does not fit the `u16`/`u32` fields, allocates `vec![0u8; total_len]`, and writes the header, table and payloads. Verify: `cargo test -p hand-daemon --lib plugin_package` asserts the header fields, both section lengths and every zero gap.
- [x] 1.2 Add a test-only package decoder and tests for the format rules: wrong magic, unsupported version, reserved type `0`, duplicate or missing section, offset below `header_len`, unaligned or overlapping offset, non-zero padding between sections, unsorted entries, wrong `entry_size` and trailing bytes are rejected; an unknown type above `2` is ignored. Verify: `cargo test -p hand-daemon --lib plugin_package` includes one negative case per rejection and a deterministic rebuild.
- [x] 1.3 Assert the builder carries raw source bytes rather than re-rendered JSON: build from a plugin whose document and script contain trailing newlines and spacing, and compare the section bytes to the files. Verify: `cargo test -p hand-daemon --lib plugin_package` fails if either section is normalized.

## 2. Canonical package fixture

- [x] 2.1 Add `openspec/fixtures/plugin-package/generate.py`, `plugin.pkg` and `README.md`: pin a small manifest and script, emit the `HPKG` header, entries and zero padding with `struct.pack`, and support `--check`. Verify: `cd openspec/fixtures/plugin-package && python3 generate.py --check` exits `0` and prints the package digest.
- [x] 2.2 Add a Rust fixture test that builds the same package from a temporary plugin tree and compares it byte for byte to `openspec/fixtures/plugin-package/plugin.pkg`, including every padding byte. Verify: `cargo test -p hand-daemon --test package_fixture`.

## 3. Template resolution and failure kind

- [x] 3.1 In `crates/daemon/src/channel/config.rs`, extract the template parsing, alias and plugin-resolution checks `install` already performs (not the configuration-directory precheck) into one public resolver that returns the template alias, the resolved plugin and the original document, and make `install` call it. Verify: `cargo test -p hand-daemon --lib channel::config && cargo test -p hand --test device_setup` still passes, including the malformed template, missing plugin and `hw_id`-carrying cases.
- [x] 3.2 Add `ErrorKind::DeviceProvisionFailed` with the wire string `device-provision-failed`, extend `ErrorKind::ALL`, and update the literal/list tests and any exhaustive matches. Verify: `cargo test -p hand-contracts` passes and `ErrorKind::ALL` contains the new kind.

## 4. `device provision`

- [x] 4.1 Add `crates/hand/src/provision.rs` and `crates/hand/src/lib.rs`, reducing `main.rs` to a `hand::cli::run()` call: validate the template through the shared resolver, build the package, project `hw_id -> port` through `discover_port_map`, open the port, `Link::put_file("/product/plugin.pkg", ...)`, `Link::get_file`, compare bytes, and return `dut`, `hw_id`, `path` and `size`. Inject discovery and opening so tests use a fake board. Verify: `cargo test -p hand --lib provision` covers a successful round trip, a refused put and a read-back mismatch, and the no-port case fails as `device-provision-failed`.
- [x] 4.2 Add `DeviceCommand::Provision { from, device, json }` to `crates/hand/src/cli.rs`, dispatch it, add the output renderer in `crates/hand/src/output.rs`, and update the `device` help text. Verify: `cargo test -p hand --test cli_shape` expects `list`, `setup`, `status` and `provision`, and `cargo test -p hand --test output_modes` covers JSON and text output.
- [x] 4.3 Add `crates/hand/tests/device_provision.rs`: a missing port reports `device-provision-failed` with empty stdout and names the hardware ID and `/product/plugin.pkg` in the message, the configuration directory is unchanged after a failed provision, no daemon starts, and a malformed `--device` is an argument error. Verify: `cargo test -p hand --test device_provision`.
- [x] 4.4 Make a broken template fail before any port is opened and keep the `config-invalid` kind; make a USB enumeration failure stay `device-discovery-failed`. Verify: `cargo test -p hand --test device_provision` covers both, asserting empty stdout wherever the test drives a process.

## 5. Documentation

- [x] 5.1 Update `doc/design.md` with the package layout, raw manifest/script sections, zero padding and 4-byte alignment, `device provision --from/--device`, the read-back comparison, the `config-invalid` / `device-provision-failed` / `device-discovery-failed` boundary, and one sentence naming the firmware change as the owner of the read-only exposure and the single slot. Verify: `grep -Fq 'HPKG' doc/design.md && grep -Fq '/product/plugin.pkg' doc/design.md && grep -Fq 'device-provision-failed' doc/design.md && grep -Fqi 'aligned' doc/design.md && grep -Fq 'hand-fw change' doc/design.md && grep -Fqi 'read back' doc/design.md && cargo doc --workspace --no-deps --document-private-items`.
- [x] 5.2 Document the new public package API in `plugin_package.rs` and the provisioning entry point in `provision.rs` with rustdoc that states the layout invariants, the zero-padding contract and the operator precondition that a running plugin must be stopped before replacement. Verify: `cargo doc --workspace --no-deps --document-private-items` reports no warnings.

## 6. Integration

- [x] 6.1 Run the whole gate and fix what it reports: `cargo test --workspace && cargo clippy --workspace --all-targets && cargo doc --workspace --no-deps --document-private-items && openspec validate --all --strict && (cd openspec/fixtures/plugin-package && python3 generate.py --check)`.

## Workflow follow-up

- Archive the change once the project's review requirements are satisfied, and verify the archived result under `openspec/changes/archive/`.
- `hand-fw` (separate repository) must map `/product/plugin.pkg` into its read-only window, write zero padding explicitly if it materializes the package, expose one range only after publication, and require the runtime to release the previous range before replacement.
- Run one real bench provision after the firmware change; a board older than `add-fs-transfer` must fail with `unsupported-method` or `malformed-frame` rather than a partial package.
