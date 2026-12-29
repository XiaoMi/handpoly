# Tasks — setup-from-plugin-document

## 1. The host half

- [x] 1.1 `prepare` takes the plugin document and an optional alias; the template layer goes.
  In `crates/daemon/src/channel/config.rs`: delete `resolve_template` and `ResolvedTemplate`;
  change the signature to `prepare(directory: &Path, from: &Path, alias: Option<&str>,
  hw_id: &str)`; decide in this order - the hardware ID's shape, an explicit alias against
  the binding rule (non-empty, no ASCII whitespace, `config-invalid` naming neither a file
  but the value and `--alias`), then the canonicalized `from` (a canonicalize failure is
  `config-invalid` naming that document: `DiscoveryError` has no `From<io::Error>`, as
  `resolve_template` already maps it) and `Plugin::load` on it, so the loader validates the
  document, its script, its channel defaults and its download block, then
  `plugin_package::build`, then the final alias (`alias` when given, else `plugin.model()`),
  then the alias-conflict `precheck`, then render exactly `alias`, `hw_id`, `plugin`
  (canonical absolute) and build `Prepared`. `precheck` keeps its three cases, and nothing is
  created or written here. The docs of `Prepared`, `DeviceSetup`,
  `prepare` and the module say the installed alias rather than a template's.

  `crates/daemon/src/channel/manager.rs` also moves: `manager_plugin_absent_degrades_and_warns`
  installs through `config::prepare`, so it installs from the plugin document with
  `Some("front-lock")` and writes its `serial:1` override with `config::set` - the writer
  `hand channel set` uses - which keeps its "the DUT's own entry stays in force" assertion
  true now that setup copies no `channels`.

  Verify: inside `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c '...'`,
  `cargo test -p hand-daemon --lib channel::config` and
  `cargo test -p hand-daemon --lib manager_plugin_absent_degrades_and_warns` both exit 0, and
  `rg -n 'resolve_template|ResolvedTemplate' crates/` prints nothing.

  OUTPUT: `cargo test -p hand-daemon --lib channel::config` exit 0 - `69 passed; 0 failed; 280
  filtered out`, including `install_takes_the_model_as_the_alias_and_writes_three_facts`,
  `install_lets_an_explicit_alias_win`,
  `install_refuses_an_explicit_alias_naming_the_value_and_the_flag`,
  `install_refuses_an_alias_another_hardware_id_claims`,
  `install_replaces_the_same_hardware_id`, `install_skips_a_broken_sibling`,
  `install_writes_nothing_without_a_document`, `setup_errors_name_the_document_a_caller_must_fix`.
  `cargo test -p hand-daemon --lib manager_plugin_absent_degrades_and_warns` exit 0 - `1 passed`,
  installing through `prepare(&directory, &plugin, Some("front-lock"), HW_ID)` and writing the
  `serial:1` override with `config::set`. `rg -n 'resolve_template|ResolvedTemplate' crates/`
  exit 1 with no output.

- [x] 1.2 The command takes `--alias` and reports the alias it installed.
  In `crates/hand/src/cli.rs`, `DeviceCommand::Setup` gains `alias: Option<String>` behind
  `--alias <ALIAS>`, and its long help says `--from` is the product plugin document,
  `--alias` defaults to the document's `model`, and the rest of the order is unchanged. In
  `crates/hand/src/setup.rs`, `run` takes the alias and passes it to `prepare`; the module
  doc, `SetupResult::dut` and `run`'s contract describe the installed alias; the in-file
  test becomes one that proves a `config-invalid` for a document fault and one for an
  invalid `--alias` reached without a daemon.

  Verify: `cargo test -p hand --lib` exits 0 and `cargo test -p hand --test cli_shape` exits 0.

  OUTPUT: `cargo test -p hand --lib` exit 0 - `37 passed`, including
  `a_document_fault_is_config_invalid_before_any_daemon_request` and
  `an_invalid_alias_is_config_invalid_without_a_daemon`; `cargo test -p hand --test cli_shape`
  exit 0 - `9 passed`, including `device_commands_are_list_setup_and_status`. `device setup
  --help` lists `--from <FILE>` ("Product plugin document (plugin.json) to install"),
  `--device <HW_ID>`, `--alias <ALIAS>` ("Alias this bench answers to; defaults to the
  document's model") and `--json`.

- [x] 1.3 `device setup`'s integration cases follow the one-artifact flow.
  In `crates/hand/tests/device_setup.rs`, replace the template helper with the plugin
  document, and cover: `--alias` omitted installs `alias` = the document's `model` and reports
  `dut` = it; an explicit `--alias` wins and the `model` names nothing; `--alias ""` and
  `--alias "front lock"` each fail as `config-invalid` naming the value and `--alias` with no
  request reaching the stand-in and no directory created; a document with no `model` (and the
  retired wrapper shape) fails as `config-invalid` naming that document, no request, no
  directory; an alias another `hw_id` claims names both files and publishes nothing; the same
  `hw_id` replaces its file; a broken sibling is skipped; the installed file holds exactly
  `alias`, `hw_id`, `plugin` in that order, `plugin` canonical and absolute; a confirmed
  publish whose local write fails still reports `config-invalid` with the re-run hint; and the
  `--json` and text output keep their five values.

  Verify: `cargo test -p hand --test device_setup` exits 0.

  OUTPUT: `cargo test -p hand --test device_setup` exit 0 - `21 passed; 0 failed; finished in
  5.52s`, covering: model as the alias with `dut: lock` and an installed file of exactly
  `alias`/`hw_id`/`plugin` in that order, `plugin` canonical from a `plugins/../plugins/lock/...`
  spelling, no `channels`, `download`, `model` or package fact; an explicit alias winning;
  `--alias ""` and `--alias "front lock"` refused with no provision request and no directory;
  an unparsable document and the retired wrapper shape both refused naming that document; a
  conflicting alias naming both files and publishing nothing; the same hardware ID replacing its
  file; a broken sibling skipped; the post-confirm write failure keeping its re-run hint; the
  five output values in both modes. Live fault text from the built binary, no daemon:
  `{"kind":"config-invalid","message":"invalid alias \"front lock\" given by \`--alias\`: an
  alias must be non-empty and contain no ASCII whitespace", ...}` and `cannot parse the plugin
  document /tmp/aliasm/wrapper.json: missing field \`model\``.

- [x] 1.4 A binding without `channels` still sees the product's defaults and a bench override
  still wins.
  In `crates/hand/tests/channel_commands.rs`, `install_binding` installs from the plugin
  document with `--alias`, and the case that relied on a template's `channels` copy instead
  proves the two facts a binding without `channels` relies on: a channel's `baud_rate` comes
  from the product document as its default, and a later `hand channel set` writes the override
  into `<HW_ID>.json` and that value wins.

  Verify: `cargo test -p hand --test channel_commands` exits 0.

  OUTPUT: `cargo test -p hand --test channel_commands` exit 0 - `24 passed`,
  `a_binding_without_channels_takes_the_product_baud_rate_and_a_bench_override_wins` and
  `channel_ls_reports_a_plugin_degradation_after_install` among them. `install_binding` installs
  from the plugin document with `--alias lock-1` and writes no `channels`; the new case proves
  the product document's own `com` entry is what resolves and supplies the default `baud_rate`,
  and that `hand channel set`'s override in `<HW_ID>.json` wins - removing it makes a
  loader-gated command fail as `config-invalid` naming the product document while the binding
  stays byte-identical.

- [x] 1.5 The prose describes one artifact.
  `README.md`'s device-setup bullet, `doc/design.md`'s setup bullet and its "A project
  template is..." paragraph, and every rustdoc in `crates/hand/src/setup.rs`,
  `crates/daemon/src/channel/config.rs` and `crates/hand/src/cli.rs` that describes the input
  say `--from` is the plugin document, `--alias` is optional and defaults to `model`, and the
  installed file holds `alias`, `hw_id` and `plugin`. Any remaining occurrence of "template"
  in these files must name something else; list each one and what it means.

  Verify: `cargo doc --workspace --no-deps --document-private-items` exits 0 with no warning,
  and the answer to `rg -n 'template' README.md doc/design.md crates/hand/src
  crates/daemon/src/channel/config.rs` holds no DUT-template use.

  OUTPUT: `cargo doc --workspace --no-deps --document-private-items` exit 0, zero warning lines.
  `rg -n 'template' README.md doc/design.md crates/hand/src crates/daemon/src/channel/config.rs`
  leaves five hits, all `download.rs`'s argv element being substituted (`:549`, `:560`, `:561`,
  `:562`, `:567`); none in `README.md`, `doc/design.md`, `config.rs`, `setup.rs` or `cli.rs`.
  Updated: README's device-setup bullet; `doc/design.md`'s setup bullet, its installed-binding
  paragraph replacing "A project template is...", its `fs.list` sentence, its conflict/output
  paragraph and its provisioning-failure bullet; the rustdoc of `prepare`, `Prepared`,
  `DeviceSetup` and the `config` module; `run` and `SetupResult::dut`; `DeviceCommand::Setup`
  and its `--from`/`--alias` help.

- [x] 1.6 The code reviewer's nits: the rendered binding is not re-validated. `prepare` no longer
  calls `validate_document(from, &rendered)`: with the alias already accepted (or the loader's
  own `model`), a hardware ID already in shape and a canonical path, nothing it renders can fail
  the loader, so the check guards nothing and no case can reach it (`validate_document` stays for
  `set`, which does validate a document it rewrites). The comment beside `installed_document`
  says why the three facts need no second pass. Where `validate_explicit_alias` states the
  binding rule, its doc comment names `identity::validate`, which states the same rule for a
  file's alias, so a future edit moves both.

  Verify: `rg -n 'validate_document' crates/daemon/src/channel/config.rs` shows only `set`'s call
  and the helper, `cargo test -p hand-daemon --lib channel::config` exits 0, and
  `cargo test -p hand --test device_setup` exits 0.

  OUTPUT: `rg -n 'validate_document' crates/daemon/src/channel/config.rs` exit 0 - only `:580`
  (`set`'s call) and `:1020` (the helper). `cargo test -p hand-daemon --lib channel::config` exit 0
  - `69 passed`; `cargo test -p hand --test device_setup` exit 0 - `21 passed`. Chain re-run on the
  same snapshot: clippy `-D warnings` exit 0, rustdoc exit 0 with no warning, `cargo fmt --check`
  exit 0. `prepare`'s doc lost the two claims that the rendered document is validated, and
  `validate_explicit_alias`'s doc names `identity::validate` and says why the rule stays written
  twice.

- [x] 1.7 Two prose leftovers of that removal say the rendered binding is validated. In
  `crates/hand/src/setup.rs`, `run`'s rustdoc lists a "rendered-document fault" among the
  `config-invalid` host faults, a fault nothing can produce now. In `doc/design.md`, the
  setup bullet still ends the host half with the installed document passing the loader's rules.
  Both shall say what the code does: the three accepted facts are rendered and no second pass
  runs; `prepare`'s own rustdoc already says so.

  Verify: `rg -n 'rendered' crates/hand/src/setup.rs doc/design.md` shows no claim that the
  rendered binding is validated, and `cargo doc --workspace --no-deps --document-private-items`
  exits 0 with no warning.

  OUTPUT: `rg -n 'rendered' crates/hand/src/setup.rs doc/design.md` leaves only true claims
  (`channel set`'s revalidation and package rendering). `cargo doc --workspace --no-deps
  --document-private-items` exit 0 with no warning. Chain on this snapshot: fmt exit 0, clippy
  `-D warnings` exit 0, workspace 35 binaries `858 passed / 0 failed`, `openspec validate --all
  --strict` `8 passed, 0 failed`.

## 2. Verification

- [x] 2.1 The whole chain: `cargo fmt --check`, the workspace suite, clippy with
  `-D warnings` and rustdoc inside `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c
  '...'`, then `openspec validate --all --strict`.

  Verify: paste exit codes and counts; `openspec validate --all --strict` ends `8 passed,
  0 failed`.


  OUTPUT: `cargo fmt --check` exit 0, no output; `cargo clippy --workspace --all-targets -- -D
  warnings` exit 0; `cargo test --workspace` exit 0 - 35 binaries, `858 passed, 0 failed, 0
  ignored`; `cargo doc --workspace --no-deps --document-private-items` exit 0 with no warning;
  `openspec validate --all --strict` exit 0, `Totals: 8 passed, 0 failed (8 items)`.