# Tasks

## 1. The resolution rule and the package cache

- [x] 1.1 In `crates/daemon/src/plugin.rs` replace `local_script`/`local_script_in`/`LocalScript`
      with `resolve(cwd: &Path, published: &Published) -> Result<Resolved, DiscoveryError>`, where
      `Published { model: String }` is the cached manifest's `model`, and `Resolved` is
      `Local(Plugin)` or `Board`. The rule: no `.hand/plugin.json` under `cwd` → `Board`; a
      document that loads and whose `model` equals `published.model` → `Local`; a document
      that fails a document rule → `config-invalid` naming it; a document whose `model`
      differs → `config-invalid` naming it and both models. `cwd` is the requesting
      command's working directory. Unit tests: the four outcomes, plus "a document for another
      model is refused even when the board holds a script", plus two `cwd`s resolving to two
      documents.
      Verify: `cargo test -p hand-daemon --lib plugin`

- [x] 1.2 Add `CachedPackage { Valid { bytes: Arc<[u8]>, manifest: Manifest }, Invalid { bytes:
      Arc<[u8]>, reason: String } }` and a worker-shared
      `packages: Arc<Mutex<HashMap<String, CachedPackage>>>` to `Control`
      in `crates/daemon/src/control.rs`; add `package(&self, hw_id) -> Option<CachedPackage>`
      and `package_needs_fill(hw_id, control_port)` beside `warm_needed`. A board that leaves
      the enumeration drops its entry where its session is dropped. Unit tests: fill on a new
      board, drop on enumeration loss, `Invalid` kept across requests. Fence cache updates
      to their originating live session: a late read/provision from a discarded session
      must neither recreate its absent entry nor overwrite a replacement session's package.
      Add a blocked-old-read regression across disappearance/replug.
      Verify: `cargo test -p hand-daemon --lib control`

- [x] 1.3 Make enumeration fill the cache: in `warm_bench`, check `package_needs_fill` for
      every enumerated control-port board before checking REPL availability or `warm_needed`.
      Enqueue one package read on its session, validate the bytes with
      `plugin::validate_manifest` and the package reader, and store `Valid`/`Invalid`.
      A no-REPL board still fills the cache but receives no warm-up. When REPL exists and
      warming is due, order `CallScript::Board` after the fill on the same session - never
      call `plugin::resolve`, because a sweep has no `cwd`. A read-purpose marker is needed
      only if fill and explicit reads require different answer handling. In
      `Turn::Provision`'s answer path, replace the entry with the compared valid package
      before `warm_published` is enqueued, without a further read. In
      `Turn::Read` for `plugin info`/`device dump`, read the board as today and refresh the
      entry on success only. Stand-in tests in `crates/daemon/tests/serve_control.rs`: one
      `fs.get` per session, refresh without a read after `device.provision`, re-read after a
      replug, no re-read for an `Invalid` package, `device.read` of the package path always
      reads the board; a control-only board fills once and is configured without a script
      delivery. Those stand-in cases are added in 4.1 together with the `device.run`
      cases that share their fixture; this task's verify is the lib suite, because the existing
      `serve_control.rs` `device.run` cases cannot pass until 4.1 migrates them.
      Verify: `cargo test -p hand-daemon --lib`

## 2. Selection by `hw_id` and the bench without identities

- [x] 2.1 Replace `Bench { identities, .. }` with `Bench { boards: Vec<Board { hw_id,
      control_port, repl_port, model: Option<String> }>, .. }` built from the enumeration plus
      the package cache; rewrite `Bench::select` to accept only a 16-hex `hw_id` that names an
      enumerated board, with `channel-not-found` hinting `--device <hw_id>` and
      `channel-attribution-ambiguous` for several boards without a selector. Delete the alias
      branch and `SELECT_HINT`'s alias wording. Update the unit tests in `control.rs`
      (`select_bench` helpers) to the new shape.
      Verify: `cargo test -p hand-daemon --lib control`

- [x] 2.2 Delete `crates/daemon/src/identity.rs` (directory resolution, `load`, `validate`,
      `validate_unique`, `read_file`, `configuration_files`, `platform_config_home` and their
      tests) and every `use` of it; delete the `sys::*::config_home` helpers and
      `crates/daemon/tests/env_paths.rs`. Remove `CONFIG_HOME_FAILURE`/`CONFIG_HOME_HINT`.
      Verify: `cargo clippy -p hand-daemon --all-targets -- -D warnings`

- [x] 2.3 Rewrite `reconcile` in `crates/daemon/src/discovery.rs` to enumerate-only: one entry
      per enumerated board, `dut = model` or `hw_id`, `configured = model.is_some()`, sorted by
      `dut` then `hw_id`. Update `device_list` tests in `crates/hand/tests/device_list.rs` and
      `crates/daemon/tests/serve_device.rs` to the new fixture: the stand-in's package bytes
      decide `configured`, and no file is written. Keep `Discovery is independent of board
      control`: `device.list` reads the cache only and performs no control read.
      Verify: `cargo test -p hand --test device_list` and `cargo test -p hand-daemon --test
      serve_device`

- [x] 2.4 In `crates/daemon/src/server.rs` `device_status`, select by `hw_id` against the
      bench's boards; drop the "configured DUT whose board is not enumerated is still reported"
      branch. In `crates/contracts/src/device.rs` add `cwd: String` to `DeviceRunParams` and in
      `channel.rs` add `cwd: String` and `target: Option<String>` to `ChannelLendParams`, both
      `#[serde(deny_unknown_fields)]`, with shape tests extended (a relative `cwd` is
      `invalid-request`). `device.list`, `device.status`, `device.provision` and `device.read`
      carry no `cwd`. In `crates/hand/src/cli.rs` rename `--dut` to `--device` on `device status`
      and the channel commands, delete `ChannelCommand::Set` and its dispatch, delete `--alias`
      from `DeviceCommand::Setup`, make `--from` default to `.hand/plugin.json`, and fill `cwd`
      from `std::env::current_dir()` in `call.rs` and `download.rs`. Update `cli_shape.rs` for the
      removed and renamed flags. Verify: `cargo test -p hand-contracts` and `cargo test -p hand
      --test cli_shape --test device_status`

## 3. Channel settings from the resolved document

- [x] 3.1 In `crates/daemon/src/channel/config.rs` delete `load`, `load_configured`,
      `read_file`, `decode_text`, `read_product`, `product_dut`, `required_plugin`,
      `resolve_plugin`, `ChannelSettingsUpdate`, `UnsetField`, `CHANGED_ON_DISK_WARNING` and
      their tests; keep `settings(manifest: Option<&Manifest>) -> DutChannels` as the two-level
      merge (document entries over defaults) and the alias uniqueness check. Unit tests: a
      document entry wins over the default, two entries claiming one alias fail, `None`
      yields the defaults.
      Verify: `cargo test -p hand-daemon --lib channel::config`

- [x] 3.2 In the channel manager, bind a board's channels from the cached package alone: `Valid` →
      `settings(Some(&manifest))`, `Invalid` or absent → `settings(None)`. The bind path takes no
      `cwd`. Remove the `plugin_warnings` plumbing and the `warning` member of `ChannelList`.
      Stand-in tests: a board with an `Invalid` package binds four channels at defaults; a valid
      package's entries apply at bind.
      Verify: `cargo test -p hand-daemon --test serve_channel`

- [x] 3.3 In `crates/hand/src/channel.rs` (or the `channel` command module) remove the `warning`
      rendering from `channel ls`; in `crates/contracts/src/channel.rs` remove
      `ChannelList.warning`.
      Rewrite the `channel ls` cases in `crates/hand/tests/channel_commands.rs`: no `warning`
      member, `dut` is the model or the hw_id, `--device` accepted and `--dut` rejected with
      exit `2`. Delete every `channel set` test.
      Verify: `cargo test -p hand --test channel_commands`

## 4. `call` and the warm-up through the rule

- [x] 4.1 In `server.rs` `device_run`, require a valid cached package, then resolve with
      `plugin::resolve(Path::new(&params.cwd), &Published { model })`; an error is the
      request's `config-invalid`; `Local` reports `source: local` with
      the document and script paths; `Board` reports `source: board` with `/product/plugin.pkg`
      for both. Delete `warm_source`'s `local_script` call - the sweep warms with
      `CallScript::Board` only (1.3). Stand-in tests in `serve_control.rs`: a matching local
      document delivers the local script and reports `injected: true` when it differs from the
      warmed package script; no local document reports `injected: false` and `source: board`;
      mismatching `model` fails with both models in the message; a broken local document fails
      naming it; two `cwd`s with matching models and different scripts each deliver their own, and
      the switch reports `injected: true`. Also add the stand-in cases 1.3 owes: one `fs.get`
      per session, refresh without a read after `device.provision`, re-read after a replug, no
      re-read for an `Invalid` package, `device.read` of the package path always reads the
      board. Until this task, `device_run` may keep the smallest compiling shim
      (`CallScript::Board` only); the `serve_control.rs` cases that asserted identity-file
      resolution are rewritten here, not in 1.3. Add the control-only cache-fill case from
      1.3, and a cold request that waits for the enumeration's fill without doing its own
      package read; ordinary channel commands remain on cached aliases/settings.
      Verify: `cargo test -p hand-daemon --test serve_control`

- [x] 4.2 Rewrite `crates/hand/tests/call.rs` fixtures: the command runs with the scratch root as
      its working directory, which holds `.hand/plugin.json` and the script, and the stand-in's
      package bytes carry the matching `model`. Keep every existing
      assertion about `injected`, `source`, `document` and `script`.
      Verify: `cargo test -p hand --test call`

## 5. `download` through the lease

- [x] 5.1 In `crates/contracts/src/channel.rs` extend `ChannelLendResult` with `document:
      LendDocument { source: "local" | "board", target: String, download: Download, image_base:
      Option<String>, channels: Vec<ChannelEntryFile> }`. Make IPC `channels` optional:
      omission is automatic download mode; an explicit nonempty array is direct group mode;
      explicit empty/null is `invalid-request`. Add literal shape tests, retaining absolute
      `cwd` validation. Share serializable download/target facts without a dependency cycle
      (existing types may move to contracts and be re-exported from daemon `plugin.rs`). In
      `crates/daemon/src/plugin.rs`, make target `channel` optional: absence means no UART;
      a present value must obey existing canonical/alias rules. Reject `{port}`/`{baud_rate}`
      without a target channel, naming document/target/placeholder. Migrate required-member
      tests: only `name`/`command` are mandatory; no-UART targets validate, including cached
      manifests and setup packages. No new method constant or package format. Minimal
      caller/fixture compilation repairs in the existing source/test boundary are allowed.
      Verify: `cargo test -p hand-contracts channel_lend` and
      `cargo test -p hand-daemon --lib plugin`

- [x] 5.2 In `crates/daemon/src/server.rs`, the channel manager and their internal lease
      helpers, select by `hw_id`, require a valid cache entry (cold requests wait for fill,
      never perform their own read), and resolve via `plugin::resolve`. Validate document,
      download block, target and channel before closing a handle or granting a lease.
      Return `LendDocument`, with board `image_base` None. Omitted IPC `channels` selects the
      target's optional channel: with UART, use request-resolved aliases/baud and the existing
      atomic close/commit path, rejecting offline before grant; without UART, require no
      CH344 attribution, close no UART and return an empty channels array. Both automatic
      modes reserve the selected board for one download across hooks/programmer; competing
      downloads of that `hw_id` fail `channel-lent`, including different targets/channels.
      Explicit groups retain per-channel conflicts/offline allowance for currently enumerated
      boards. Every new lend selects only current control-port enumeration: remove retained-
      binding selection fallback and refuse a new lend to an absent old hw_id as
      channel-not-found. Existing leases retain ownership, rings, release/cleanup and safe
      last-release replacement; migrate the replacement test to acquire its two leases
      before departure, retaining the ring/last-release assertions and adding absent-old-
      identity refusal. No old-design compatibility path remains. Ordinary cached aliases
      are unchanged; models are display values, never selectors. Extend explicit/idempotent/stale/wrong-owner release and
      disconnect/abort/shutdown cleanup to board-only leases; failed acquisition leaves no
      leaked board reservation. Migrate `serve_lease.rs` fixtures and add no-CH344/no-UART,
      validation-before-close, local aliases/baud, competing-download and cleanup regressions.
      Retain existing atomicity, cancellation, hotplug, ring and recovery assertions.
      Verify: `cargo test -p hand-daemon --test serve_lease`

- [x] 5.3 In `crates/hand/src/download.rs` remove the TODO placeholder and every host binding/
      document/target/channel loader. Screen args, request `channel.lend` with selector,
      optional target and absolute cwd, OMIT IPC `channels`, and use `LendDocument` facts.
      Validate the host image after the result but before hooks/programmer; board source
      requires explicit `<IMAGE>`. Every failure after acquisition releases exactly once,
      preserving the primary failure kind. Keep existing programmer/tool lookup, template,
      declared hooks, execution and report assertions. Remove implicit hook discovery:
      omitted pre/post hooks always skip, even if the selected script defines the conventional
      functions; only the selected target's explicit names execute, with intentional sharing
      allowed. Add no script/effective-hook carrier or compatibility scan to LendDocument.
      Migrate convention tests to explicit-only expectations for local and board sources,
      and cover different targets' distinct hooks plus explicit shared functions.
      No-UART targets use no port/baud placeholders
      or channel-list request and retain their board lease across hooks/programmer. In
      `crates/hand/src/output.rs`, keep eleven names/order, with channel/port null for no-UART
      (text `-`), and strings for UART. Migrate `download.rs`, `download_tools.rs` and affected
      output/client fixtures to cwd-local `.hand/` and matching package bytes; no second
      resolver/codec. Retain business assertions except the approved removal of host-based
      selection/implicit hooks, image-validation timing and optional UART semantics. Add SWD/no-UART success with power hooks, null output,
      pre-program image failures and checked board-only lease release, board source needing
      `<IMAGE>`, and mismatch rejection before grant. Do not advance the separate
      `cover-download-on-windows` change.
      Verify: `cargo test -p hand --test download --test download_tools`

## 6. `device setup` and the skill manual

- [x] 6.1 In `crates/daemon/src/channel/config.rs` reduce `prepare` to `prepare(from: &Path)
      -> Result<Prepared, DiscoveryError>` (no directory, no alias), delete `install`,
      `DeviceSetup` and the alias-conflict precheck; in `crates/hand/src/setup.rs` drop
      `alias`, drop `SetupResult.file`, default `--from` to `.hand/plugin.json`, and report
      `dut` as the document's `model`. In `crates/hand/src/output.rs` render the four members.
      Rewrite `crates/hand/tests/device_setup.rs`: no file is written outside the scratch
      root, `--alias` is rejected with exit `2`, the default `--from` is used when the
      document sits at `.hand/plugin.json`, republishing confirms again.
      Verify: `cargo test -p hand --test device_setup`

- [x] 6.2 Rewrite the Device, Channel and "Typical agent workflows" sections of
      `crates/hand/src/skill.md`: `.hand/plugin.json` as the product document, `--from`'s
      default, no `--alias`, `hw_id`-only selection with `--device` everywhere, the resolution
      rule paragraph (`model` pairing, `source: local`/`board`, a differing `model` refused, the
      directory being the one the command runs from), `channel set` removed, and one sentence that
      files under the old identity directory are no longer read. Document optional target
      `channel`, no-UART/SWD without CH344 or fabricated port, board download ownership,
      nullable channel/port output, explicitly declared per-target power hooks and board-source
      explicit image. State that omitted hooks skip even when conventional functions exist,
      and different targets share a hook only by explicitly naming it.
      Update `crates/hand/tests/skill_manual.rs` and `windows_skill.rs` to
      assert the new phrases and the absence of `channel set` and `--dut`.
      Verify: `cargo test -p hand --test skill_manual --test windows_skill`

- [x] 6.3 In `crates/daemon/src/plugin_package.rs` and `crates/hand/src/dump.rs`, keep the package format and
      the byte-exact export unchanged; confirm `device dump` still reads the board rather than
      the cache (D10) and that its tests still pass with `.hand/` fixtures.
      Verify: `cargo test -p hand --test device_dump --test plugin_info`

## 7. Integration

- [x] 7.1 On Windows and Linux run `cargo fmt --check`, `cargo clippy --workspace
      --all-targets -- -D warnings`, `cargo test --workspace` (Linux with `TMPDIR=/tmp`) and
      `cargo doc --workspace --no-deps --document-private-items`; confirm the identity
      directory is no longer read/written and no identity module, active `channel set`
      command or `--dut` option remains. Audit `git grep -n "identity::\|channel set\|--dut"
      crates/`; negative compatibility tests and the manual's orphan-file notice are allowed,
      but every runtime match or transitional shim must be removed. Preserve the completed
      `output_modes.rs` caller migration; no missing native host may be claimed verified.
- [ ] 7.2 On the STM32H743 bench, from a directory holding `.hand/plugin.json` with
      `model` `stm32h743` and a SWD target with NO `channel`: coordinate verification of
      the changed CLI with the installed-path preference (the old binary is not evidence
      for new behavior). Delete the old file under `%APPDATA%\hand\devices\` for the board,
      publish the no-UART package using `hand device setup --device 08DBBFF88E249747 --json`,
      run `hand device list --json` (expect `dut: stm32h743`, `configured: true`),
      `hand download --device 08DBBFF88E249747 --json` (expect `exit_code: 0`, channel/port
      null; power_on before SWD, no target UART communication), then `hand call power_off
      --device 08DBBFF88E249747 --json` (expect `source: local`). Rename `model` to another
      value and confirm `hand call` fails naming both models; rename it back.

## Workflow follow-up

- Archive the change after the project's review requirements are satisfied.
- Verify the archived result.
