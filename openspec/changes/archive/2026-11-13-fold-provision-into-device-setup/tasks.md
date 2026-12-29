# Tasks: fold package publishing into `device setup`

Every task is one commit-sized step with one runnable check. A task is done only when its `Verify`
line exits `0` in a workspace whose other checks also pass.

## 1. The pipeline

- [x] 1.1 Split `hand_daemon::channel::config::install` into `prepare(directory, template, hw_id)`
  and `Prepared::install(self)` so the host-side rules and the write can be separated by a publish.
  `prepare` keeps every rule `install` applies today in the same order - hardware ID, template,
  plugin, package build, alias precheck, rendered document and its validation - creates no directory
  and writes no file; `Prepared` carries the built package bytes (`Prepared::package()`), the
  rendered bytes, the target path, the alias and the hardware ID. Update **both** callers to the new
  names without changing what they assert: `channel/manager.rs:3111` and the CLI's `device_setup`
  in `cli.rs:891`, which still only installs until 1.2 wires the publish in.
  Verify: `cargo test -p hand-daemon` and `cargo test -p hand --lib` and `cargo build -p hand`

- [x] 1.2 Rename `crates/hand/src/provision.rs` to `crates/hand/src/setup.rs` and compose the whole
  order there: `prepare`, one `device.provision` request carrying `Prepared::package()`,
  `Prepared::install`, render. The host half must run before any daemon request, and the write must
  follow a successful answer. The result type carries `dut`, `hw_id`, `file`, `path` and `size`. The
  rename forces four mechanical edits outside `setup.rs` - the module declaration in `lib.rs`, the
  call path in `cli.rs`'s `Provision` arm, and the imports in `output.rs` and `plugin_info.rs` - plus
  the test that imported the old module; sections 2.1-2.3 then finish those files.
  Verify: `test -e crates/hand/src/setup.rs && test ! -e crates/hand/src/provision.rs && cargo build -p hand && cargo test -p hand --lib`

- [x] 1.3 Keep the daemon request exactly as it is: one `device.provision` carrying the hardware ID,
  `/product/plugin.pkg` and the built bytes, no new parameter and no second request.
  Verify: `rg -n 'METHOD_DEVICE_PROVISION' crates/hand/src` shows one call site

- [x] 1.4 A configuration write that fails after a confirmed publish reports `config-invalid` naming
  the target path, with a hint that the package is already published and that re-running writes the
  binding; the board is never rolled back.
  Verify: `cargo test -p hand --test device_setup`

## 2. The command surface

- [x] 2.1 Remove the `Provision` subcommand from `crates/hand/src/cli.rs`, dispatch `Setup` to the
  pipeline, and rewrite `device setup`'s long help so it describes installing and publishing and no
  longer claims to work offline.
  Verify: `cargo run --bin hand -- device setup --help` mentions publishing, `cargo run --bin hand -- device provision --help` exits non-zero, and `cargo test -p hand --test cli_shape`

- [x] 2.2 Replace the two renderers in `crates/hand/src/output.rs` with one that prints `dut`,
  `hw_id`, `file`, `path` and integer `size` in both modes, in that order, and delete
  `device_provision*`.
  Verify: `cargo test -p hand --test output_modes`

- [x] 2.3 Update `crates/hand/src/lib.rs`'s module list and doc comments so no comment describes a
  `device provision` command.
  Verify: `rg -n 'device provision' crates/hand/src` prints nothing

## 3. Hints and documentation

- [x] 3.1 Change the three daemon-side hints in `crates/daemon/src/server.rs` to name
  ``hand device setup --from <FILE> --device <hw_id>``, keeping each branch's kind and message.
  Verify: `cargo test -p hand-daemon --test serve_control`

- [x] 3.2 Update the CLI-side tests that pin those hints.
  Verify: `cargo test -p hand --test plugin_info --test plugin_run`

- [x] 3.3 Update `README.md` and `doc/design.md` to describe one command instead of two, including
  the pipeline order, the five-member output and the publish-then-bind recovery.
  Verify: `rg -n 'device provision' README.md doc` prints nothing

## 4. Tests for the merged behaviour

- [x] 4.1 In `crates/hand/tests/device_setup.rs`, cover the ordering: a broken plugin, a conflicting
  alias and a rendered-document fault each reach no daemon, create no directory and leave the target
  absent; a board failure (absent port, refused put, mismatched read-back) leaves the target absent
  or old; a confirmed publish writes the file and reports five members; a second run writes the same
  bytes; and the installed document holds exactly the template's members plus `hw_id`, so an extra
  package path, size or timestamp member is asserted absent.
  Verify: `cargo test -p hand --test device_setup`

- [x] 4.2 In the same file, cover the post-publish asymmetry: a stand-in daemon answers a confirmed
  publish while the configuration directory is read-only, and the command fails as `config-invalid`
  naming the target with the re-run hint, writes no file, and prints no success object.
  Verify: `cargo test -p hand --test device_setup` prints a result for that case by name

- [x] 4.3 Delete `crates/hand/tests/device_provision.rs` and re-home all seven of its cases in
  `crates/hand/tests/device_setup.rs`, renamed for the merged command: no port names the board and
  `/product/plugin.pkg`; a malformed hardware ID is an argument error; a broken template is
  `config-invalid` before a daemon; an enumeration failure keeps `device-discovery-failed`; a
  successful run reports the daemon's answer and writes the configuration; an older daemon is
  `ipc-unavailable` naming the method; a slow daemon gets no client deadline. No case is dropped.
  Verify: `test ! -e crates/hand/tests/device_provision.rs && cargo test -p hand --test device_setup`

- [x] 4.4 Pin the removed surface: `device provision` is an unknown subcommand, and `device setup
  --help` lists neither an offline mode nor a second command.
  Verify: `cargo test -p hand --test cli_shape`

## 5. Whole-workspace gate

- [x] 5.1 Run the workspace checks the repository requires.
  Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo doc --workspace --no-deps --document-private-items`

- [x] 5.2 Validate the change's artifacts.
  Verify: `openspec validate fold-provision-into-device-setup --strict`
