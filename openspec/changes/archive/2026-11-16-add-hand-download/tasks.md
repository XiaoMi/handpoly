# Tasks — add-hand-download

## 1. The command

- [x] 1.1 `crates/daemon/src/channel/config.rs`: add `pub struct DutProduct` (`file`, `plugin`,
  `dut`) and `pub fn product_dut(directory: &Path, hw_id: &str) -> Result<DutProduct,
  DiscoveryError>`. It reads the configuration files in the loader's sorted order, decodes each
  identity with `identity::read_file`, and works on the one declaring `hw_id`; that file then goes
  through the loader's own document decode, `Plugin::load` and `build`, so its channel entries are
  validated and merged exactly as discovery merges them. Unlike `load`, a missing `plugin` member, a
  `plugin` that is not a string, and a document that does not load are fatal `config-invalid` naming
  the configuration file (or the document, for the document's own errors); the function reads only
  that one file and degrades nothing. A directory with no file declaring `hw_id` is
  `channel-not-found`. Add rustdoc stating that difference from discovery and why it exists, and unit
  tests: found by declared identity rather than file name; DUT `baud_rate` over the document's over
  115200; missing `plugin` member; non-string `plugin`; broken document; no matching file; a broken
  sibling that is not selected.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon channel::config'`
  exits 0 with the new cases named, and `rg -n 'pub struct DutProduct|pub fn product_dut'
  crates/daemon/src/channel/config.rs` shows both.

  OUTPUT: exit 0 - `channel::config` `70 passed; 0 failed; 269 filtered out` with the five new
  cases named (`product_dut_finds_the_file_by_declared_identity`,
  `..._merges_the_baud_rate_like_the_loader`, `..._refuses_the_faults_discovery_degrades`,
  `..._without_a_matching_file_is_channel_not_found`, `..._leaves_a_broken_sibling_to_the_sibling`),
  the 65 pre-existing cases green; `rg` answers `:293 pub struct DutProduct {` and
  `:323 pub fn product_dut(...)`.

- [x] 1.2 `crates/hand/src/download.rs` (new), with `crates/hand/src/cli.rs`,
  `crates/hand/src/output.rs`, `crates/hand/src/client.rs` and `crates/hand/src/lib.rs` carrying the
  wiring. The command settles, in this order and stopping at the first failure: the `--target`
  refusal; the selected DUT (`identity::load`, alias then `hw_id`, or one configured DUT, or
  `device.list` narrowed to configured-and-online entries); `product_dut` and the `download` block;
  the image (`<IMAGE>` against the working directory over the document's, made absolute, `metadata`,
  `is_file`, readable); the two hooks (declared name, else a column-zero `def NAME(` line in the
  script); the channel (`CanonicalChannel::parse` then the document's single alias) and the merged
  `baud_rate`; then `cli::device_endpoint()`, `channel.list` for that DUT and channel (`offline` is
  `channel-offline`, a missing row `channel-not-found`). Then one `LeaseSession::connect` and one
  `channel.lend` (`dut: Some(hw_id)`, `channels: [canonical]`, `holder: "download"`), argv rendered
  from the lease's `port` plus `baud_rate` and the image, `device.run` for the pre-hook, the child
  (`stdin` null, both streams piped and drained concurrently, text mode copying each chunk to stderr
  and both modes keeping the last 1 MiB), `device.run` for the post-hook, and exactly one
  `session.release` on every path with the first failure winning. Spawn failure is `config-invalid`
  naming the program; a non-zero or signalled exit is `device-provision-failed` naming the status and
  the kept last 2000 bytes of each non-empty stream. `cli.rs` gains the `Download` variant
  (`<IMAGE>` optional positional screened for empty and all-ASCII-whitespace, `--device` with the
  existing selector screen, `--target` screened for empty, `--json`) and its dispatch arm; `output.rs`
  gains the ten-member object and the `name: value` text with `-` for a skipped hook; `client.rs`
  drops the three `#[allow(dead_code)]` attributes on `LeaseFailure` and `LeaseSession`; `lib.rs`
  registers the module. Nothing prints before the release succeeded.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo build -p hand && cargo run -q -p
  hand -- download --help'` exits 0 and shows `[IMAGE]`, `--device`, `--target` and `--json`; `rg -n
  'allow\(dead_code\)' crates/hand/src/client.rs` reports no lease-related hit.

  OUTPUT: exit 0 - `hand download --help` shows `Usage: hand download [OPTIONS] [IMAGE]`, `[IMAGE]`,
  `--device <DEVICE>`, `--target <TARGET>` and `--json`; `rg 'allow\(dead_code\)'
  crates/hand/src/client.rs` has no hit, the three lease attributes gone; the same two crates pass
  `cargo clippy --all-targets` with no warning.

- [x] 1.3 `crates/hand/tests/common/mod.rs`: serve several requests on one connection (loop until the
  peer closes) instead of exactly one, and add scripted answers for `device.list`, `channel.list`,
  `channel.lend` and `channel.release` beside the existing `device.status`, `device.provision`,
  `device.read` and `device.run`, each defaulting to `unknown-method` so no existing test changes
  meaning. Keep the recorded-request list in arrival order, and keep the constructor set small: one
  new constructor (or builder) that supplies the four additions. This is what lets `crates/hand`'s
  tests drive a lease and observe the request order without a board.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test --test call --test
  device_list --test device_status --test plugin_check'` exits 0 with the pre-existing counts.

  OUTPUT: exit 0 - the four suites keep their pre-existing counts (call 15, device_list 3,
  device_status 6, plugin_check 7 - each equal to the file's `#[test]` count, so none was added or
  lost). The stand-in now serves every request line of a connection until the peer closes (one
  thread per connection, so an open lease connection never blocks other calls), records requests in
  arrival order, answers `device.list`, `channel.list`, `channel.lend` and `channel.release` beside
  its four existing methods - each defaulting to `unknown-method` - and gains
  `start_with_download(sandbox, DownloadAnswers)`.

- [x] 1.4 `crates/hand/tests/download.rs` (new): parser cases (`""` and all-whitespace `<IMAGE>`,
  empty `--device`, empty `--target`, exit 2, no socket); `--target` refusal before any request; one
  case per local fault (no `download` block, no `plugin` member, missing document, no image at all,
  absent image, directory image, unreadable image); selection (alias beats a matching `hw_id`,
  unmatched selector, one configured DUT with no daemon contact, several configured DUTs with one
  online, none online, two online); an `offline` row refused before `channel.lend` and a `lent` row
  left to the lend; the convention finding `def pre_download(`, skipping its absence and ignoring an
  indented one; a declared hook called although the script lacks it; the full order (`channel.lend`,
  pre-hook, child, post-hook, `channel.release`) with the request params asserted; a child that exits
  non-zero (no post-hook, release still requested, `device-provision-failed` carrying the status and
  the message tail); a failing pre-hook (no child, release requested, its kind forwarded); a spawn
  failure; a release failure after success; a successful run in text mode (child output on stderr,
  summary on stdout, no JSON) and with `--json` (one object, exactly the ten members, child output
  inside it and absent from the terminal). Use only the stand-in, a scratch project under the
  sandbox `HOME` and `/bin/sh -c` (or a scratch script) as the programmer.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test --test download'` exits 0
  with every case named.

  OUTPUT: exit 0 - `--test download` `31 passed; 0 failed`, every required case named: the three
  parser rejections, `a_target_is_refused_before_any_request`, the four local faults, the six
  selection cases, `an_offline_channel_is_refused_before_the_lease`,
  `a_lent_channel_is_left_to_the_lend`, the three convention cases, the declared-hook case,
  `the_whole_sequence_runs_in_order`, the failing child/pre-hook/spawn cases,
  `a_release_failure_after_success_is_reported`, `a_failing_child_outranks_a_failing_release`, and
  both output modes.

- [x] 1.5 `README.md` and `doc/design.md`: add the command to the capability list beside `hand call`
  and one design bullet describing selection, precheck order, the lease-across-a-programmer rule,
  hook convention, streaming and the failure mapping; amend §4.4 to record that a lease may now
  outlive the request that acquired it while an external programmer runs. Change nothing else in
  either file.

  Verify: `rg -n 'hand download' README.md doc/design.md` names both files, and `git diff --numstat`
  lists exactly those two files for this task.

  OUTPUT: exit 0 - `rg 'hand download'` names `README.md:15` (the capability line) and
  `doc/design.md:121` (the new design bullet) plus `:113`/`:174` (the existing override sentence and
  the new §4.4 lease bullet); `git diff --numstat` for the task lists exactly `README.md` and
  `doc/design.md` (1/0 and 2/0).

- [x] 1.6 `crates/hand/src/download.rs`: close review nit 1 - a lend answer without a port for the
  requested channel returns past the lease today, so the explicit release is skipped and only the
  connection close gives the channel back. Every failure the command reports after a lease exists
  shall reach the same single release, including this one; keep the failure precedence (that failure
  wins over a failed release).

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test --test download'` exits 0,
  and a new case whose lend answer omits the port asserts the recorded sequence ends with
  `channel.release` and that the reported kind is `ipc-unavailable`.

  OUTPUT: exit 0 - `--test download` `33 passed; 0 failed`; the new case sends a lend answer with no
  port for the channel and asserts the recorded sequence still ends with `channel.release` and the
  reported kind is `ipc-unavailable`. The post-lease failures now share one release with a single
  precedence rule (first failure wins), so the explicit release covers every path the command
  reaches and the connection close is the fallback only for paths it never reaches.

- [x] 1.7 `crates/daemon/src/channel/config.rs`: close review nit 2 - `read_product` repeats the
  first four steps of `validate_text` (read, parse, decode, identity), while its rustdoc and design
  D2 say the two paths share every helper. Split the decode half out of `validate_text` and have
  `read_product` call it, so a rule added there cannot skip the download path; behaviour and messages
  stay identical.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon channel'`
  exits 0 with the same counts, and `rg -n 'from_value' crates/daemon/src/channel/config.rs`
  shows one decode site, not two.

  OUTPUT: exit 0 - `cargo test -p hand-daemon channel` `168 passed` and `channel::config`
  `70 passed; 0 failed; 269 filtered out`, with no test added, removed or renamed by the task. The
  new `decode_text` holds the read/parse/decode/identity half and is called from `read_product`
  (`:343`) and `validate_text` (`:758`), which now differ only in what they do with the `plugin`
  member; `rg` shows one `from_value` site (`:748`). Messages unchanged.

- [x] 1.8 `crates/hand/tests/download.rs`: close review nit 3 - two witnesses the delta spec claims but
  no case exercises. (a) `settle_image`'s command-line branch: a relative `<IMAGE>` beside a different
  declared `image`, asserting the reported `image` is the absolute command-line path and the document's
  file is not used. (b) one run rendered in both modes: the same bench, text then `--json`, asserting
  the text lines and the object name the same eight facts.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test --test download'` exits 0
  with the new cases named.

  OUTPUT: exit 0 - `--test download` `35 passed; 0 failed`. The command-line-image case passes a
  relative `<IMAGE>` beside a different declared `image` and asserts the reported image is the
  absolute working-directory path, unequal to the document's; the paired case runs one bench in text
  then `--json` and asserts both name the same eight facts.

- [x] 1.9 `crates/hand/src/cli.rs`: close review nit 4 - the `after_help` trailer names `hand download
  [<IMAGE>] [--device <DEVICE>]` while every sibling names its `--json`; give the new entry
  `[--target <TARGET>] [--json]` too, without touching another command's text.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo run -q -p hand -- --help'` shows
  the complete spelling for `download`.

  OUTPUT: exit 0 - `hand --help`'s trailer now spells
  `hand download [<IMAGE>] [--device <DEVICE>] [--target <TARGET>] [--json]`, and no other command's
  text moved.

- [x] 1.10 Tests the verifier's report shows are missing, plus one comment drift:
  `crates/hand/tests/download.rs` gains (a) the channel-list answer with no row for the requested
  channel (kind `channel-not-found`, no `channel.lend`), which is the delta's "The bench does not
  carry the channel" scenario; (b) a configuration directory with no DUT file at all
  (`channel-not-found`, naming the directory, no daemon contact); (c) a post-download hook that fails
  after a successful child (the failure is reported with its own kind, the lease is released, and the
  programmer's success is not reported as a success). `crates/hand/src/download.rs`'s capture comment
  shall name `hand_daemon::repl`'s cap as the same number instead of repeating "1 MiB" as if it were
  a second constant.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test --test download'` exits 0
  with the three new cases named.

  OUTPUT: exit 0 - `--test download` `38 passed; 0 failed`. `a_channel_list_without_the_documents_channel_is_refused`
  sends a list carrying only a `serial:0` row, gets `channel-not-found` naming `serial:3`, and records
  exactly `channel.list` (no lend); `a_configuration_directory_without_a_dut_is_refused` gets
  `channel-not-found` naming the empty directory and records no request; and
  `a_post_hook_that_fails_after_the_child_reports_its_own_kind` proves the child ran (its marker file
  exists), forwards the post-hook's `config-invalid` unchanged, prints nothing in `--json` mode and
  still records `channel.release`. `CAPTURE_BYTES` is now `hand_daemon::repl::CAPTURE_CAP`, the same
  bound `hand call` uses, so no second copy of the number remains.

## 2. Acceptance

- [x] 2.1 Bench acceptance on board `05B8FFD649769855` with the BL618D DUT (`GPIO28`=BOOTSEL,
  `GPIO29`=CHIP_EN, `serial:3` = `/dev/ttyACM5` @ 2000000), run by the lead and recorded in
  `/tmp/team/add-hand-download-acceptance.md`: a scratch project whose `plugin.json` declares the
  `download` block (`channel` `serial:3`, `command` a retry wrapper passing `{port}`, `{baud_rate}`,
  `{image}` to `bflb-mcu-tool-uart`, `image` `~/Work/flashtest/blank_1MiB.bin`, `pre_download` and
  `post_download`), `actions.py` defining both hooks (BOOTSEL and CHIP_EN handling), installed with
  `hand device setup`; `hand download` of the blank image in text mode and another run with
  `--json` (the command-line image may be used there, since it wins over the document's) with `hand
  channel ls` polled concurrently (expect `serial:3` `lent` during the run, `capturing` after);
  restore of the BL618D application image through the same command; `hand channel read serial:3`
  showing the 2 M application log after the post-hook reset; and the board's `/product/plugin.pkg`
  restored to the 239-byte canonical fixture with the scratch DUT configuration removed afterwards.

  Verify: the transcript holds the command lines, exit codes and the named observations, and
  `fstool` reports `/product/plugin.pkg` at 239 bytes with the fixture's sha256.

  OUTPUT: `/tmp/team/add-hand-download-acceptance.md` holds the transcript. On
  `XDG_CONFIG_HOME=/tmp/team/add-hand-download/config-home`: `hand device setup` wrote the binding and
  published 870 bytes; `hand download` of the document's blank image in text mode exited 0 with the
  programmer's progress on stderr and the eight-line summary on stdout; the command-line override run
  in `--json` exited 0 with exactly the ten members, an empty command stderr, and the child reporting
  `Serial port is /dev/ttyACM5` / `Baudrate is 2000000` (the DUT file's 2000000 over the document's
  115200); a 200 ms `hand channel ls` poll saw `serial:3` go `capturing` -> `lent` at the lend and a
  later list showed `capturing` again after the lease ended; the three-piece restore through the
  command with `BLFlashCommand-ubuntu --config=/tmp/flashtest/restore.ini` exited 0 with
  `Flash writing succeeded`. The bench's `serial:3` is wired to the DUT's ROM download UART
  (GPIO21/22) and not to its application-log UART (GPIO11/12), so the accepted 2 M proof is
  `hand call pre_download` -> `hand channel send serial:3 --raw 55555555` (`sent: 4`) ->
  `hand channel read serial:3` (`T0s=`, the ROM's `OK`). `post_download` returned the DUT to normal
  mode, the daemon was stopped, and `fstool` restored `/product/plugin.pkg` to the fixture:
  `239` bytes, sha256 `d4399320...fd7a944`, byte-identical.

## 3. The whole chain

- [x] 3.1 The whole chain, run once in the verify stage: `cargo fmt --check` unwrapped, then the
  workspace suite, clippy with `-D warnings` and rustdoc inside
  `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c '...'` (the hardware-free namespace keeps the
  pre-existing `device_setup::no_port_reports_the_board_and_the_published_path` failure out of the
  run), then `openspec validate --all --strict`.

  Verify: each command exits 0 and its tail is recorded.

  OUTPUT: exit 0, run by the verifier and re-run once. `cargo fmt --check` clean; the namespaced
  workspace suite green - 35 suites, `843 passed; 0 failed` (the 840 of round 1 plus task 1.10's three
  cases), the pre-existing `device_setup::no_port_reports_the_board_and_the_published_path` inside the
  namespace; `cargo clippy --workspace --all-targets -- -D warnings` with no warning; a fresh-target
  `cargo doc --workspace --no-deps --document-private-items` with zero warning lines and the new
  `CAPTURE_CAP` link resolving; `openspec validate --all --strict` `8 passed, 0 failed`.
