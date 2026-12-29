# Tasks

## 1. Contracts, the REPL port and the local source

- [x] 1.1 Add the daemon method's shapes to `crates/contracts`: `METHOD_DEVICE_RUN = "device.run"`,
      `DeviceRunParams {hw_id}`, and `DeviceRunResult {hw_id, source, document, script, stdout,
      truncated}` where `source` serialises as `local` or `board` and `truncated` is always present.
      Re-export them from `lib.rs` beside the other device shapes. Extend the doc comment of the
      existing `ChannelClientTooSlow` kind so it also names an expired run budget; the kind list and
      every identifier stay as they are, and no kind is added.
      Verify: `cargo test -p hand-contracts`

- [x] 1.2 Project the REPL port in `crates/daemon/src/discovery.rs`: `project_repl_map(ports) ->
      BTreeMap<hw_id, port>` over USB interface 0, sharing the vendor/product/serial validation and
      the sorted-first-wins rule with `project_port_map`, and fill `Bench`'s two maps from one
      enumeration in `discover_interface_maps`, which stays the only production path (no second
      public enumeration). Unit tests cover a board that reports both interfaces, a control interface
      alone, an unrelated device, and a malformed serial. Extend `Bench` in
      `crates/daemon/src/control.rs` with `repl_ports`, and update every fake
      `BenchSource` in the workspace so one snapshot still answers for both ports.
      Verify: `cargo test -p hand-daemon discovery:: && cargo test -p hand-daemon control::`

- [x] 1.3 Add `plugin::local_script(hw_id) -> Result<Option<LocalScript>, DiscoveryError>` to
      `crates/daemon/src/plugin.rs`, with `LocalScript {document: PathBuf, script: PathBuf, bytes:
      `Vec<u8>}`. It reads the identity configuration directory's `*.json` files in sorted order
      with the identity loader's parse and identity rules, takes the file whose parsed identity
      declares the board, validates that file's alias and `channels` with the channel loader's rules,
      resolves `plugin` against that file's directory and the document's `script` against the
      document, and returns the script's bytes as stored. `Ok(None)` only for the three absences the
      design lists; an unparsable or identity-invalid file anywhere in the directory, a duplicated
      `hw_id`, an invalid declaring file, and a local document or script that exists but cannot be
      used are `config-invalid` naming the file and the rule, never a fallback. Tests cover each row
      of the design's table, including the unparsable-file and duplicate-claim rows.
      Verify: `cargo test -p hand-daemon plugin::`

## 2. The REPL and the run turn

- [x] 2.1 Add `crates/daemon/src/repl.rs`: the raw-REPL client behind a `ReplBackend` trait
      (`execute(&mut self, script: &[u8], budget: Duration) -> Result<ReplReply, ReplError>`) so the
      framing is testable without hardware, and `SystemRepl` opening the port 115200 8N1 with no flow
      control. Implement the design's three-step framing: `Ctrl-A` until the raw prompt, script bytes
      then `Ctrl-D`, split `OK` / stdout / stderr at the two `\x04` delimiters, then `Ctrl-B` and a
      best-effort friendly prompt. One fixed 5 s budget for the script's execution, from
      sending the bytes to the second delimiter; on expiry write `Ctrl-C`, drain within a fixed 1 s
      grace outside the budget, and report the expiry apart from a transport failure, whatever the
      drained stderr holds. Entering and leaving the raw mode each get a fixed 1 s bound, a prompt
      that never arrives is `channel-offline` and drops the handle, and the leave step is best
      effort. Cap captured stdout at 1 MiB, keep reading to the delimiters, and report
      whether the cap cut the output; cap stderr the same way. Tests drive the framing over a scripted
      transport: success with output, success with no output, a traceback, an empty-banner timeout, an
      execution timeout, a leave whose friendly prompt never arrives (still answering within its 1 s
      bound), the truncation cap, a reply whose stdout is not valid UTF-8 (reaching the caller as
      bytes, uncut), and a reply that never delimits stderr.
      Verify: `cargo test -p hand-daemon repl::`

- [x] 2.2 Extend `crates/daemon/src/control.rs` with `Turn::Run {source, reply}` and
      `Control::run(hw_id, control_port, repl_port, source)`, where `source` is the
      `plugin::LocalScript` bytes or `Board`. The worker keeps the REPL handle beside the control
      handle, opens it on the session's first run, and reuses it for later runs. `Board` reads
      `/product/plugin.pkg` with `get_file`, runs `plugin_package::inspect`, and takes the script
      section's slice, reporting an absent or invalid package as its own failure. A failure whose
      exchange ends without both delimiters before the budget expired - no prompt, a port lost
      mid-run, a malformed reply - drops only the REPL handle and keeps the session, while a raised
      script or an expired budget keeps it even if its drain never reaches the delimiters; a control
      failure keeps the existing rule.
      The run is served after the turns queued ahead of it and does not delay another board; a
      departed client's queued run is abandoned untouched. Fake board and fake REPL tests cover both
      sources, a raised script, both timeouts, the absent and the invalid package, an unopenable REPL
      port, the shared session across two runs, a run queued behind a provision, a run whose
      budget expired while its output was also cut, a run after a prompt-failure drop that opens the
      port again, and a dropped session that frees the REPL handle so a second opener can take the
      port after `Control::shutdown`.
      Verify: `cargo test -p hand-daemon control::`

- [x] 2.3 Serve `device.run` from `crates/daemon/src/server.rs`: decode `{hw_id}`, resolve the board's
      control and REPL ports from one bench snapshot, call `plugin::local_script`, then
      `Control::run`, decode the captured bytes as UTF-8 with invalid sequences replaced, and answer
      `{hw_id, source, document, script, stdout, truncated}`. Map the failures exactly as the design's
      table states: `channel-not-found` for a selector naming a board that does not enumerate,
      configured or not; `channel-offline` for a board that enumerates without interface 0, an
      unopenable port, a missing raw prompt or a transport failure; `channel-client-too-slow` for the
      expired 5 s budget; `config-invalid` for a local fault, an absent or invalid board package and a
      raised script, whose message names the source and carries the traceback up to the cap.
      `ipc-unavailable` is the CLI's mapping. Add no kind.
      Verify: `cargo test -p hand-daemon --test serve_control run`

## 3. The command

- [x] 3.1 Add `hand plugin run --device <HW_ID> [--json]` in `crates/hand/src/plugin_run.rs` and wire
      it in `cli.rs` beside `check` and `info`: validate the hardware ID before any endpoint is
      resolved, ensure a daemon answers, call `device.run` on the deadline-free path, print the run's
      facts through `output::plugin_run` (`name: value` lines with `stdout:` last in text mode, one
      object in `--json`), and forward every failure with its kind. Extend the stand-in daemon in
      `crates/hand/tests/common/mod.rs` to answer `device.run`, keeping `start` answering
      `unknown-method` for it.
      Verify: `cargo test -p hand --test device_status --test device_provision --test plugin_info`

- [x] 3.2 Cover the command in `crates/hand/tests/plugin_run.rs`, including a run whose bytes are not
      valid UTF-8 and whose `stdout` therefore carries the replaced reading: a local source reports
      `source: local` with the document and script paths and the script's output; a board source
      reports `source: board` with both paths `/product/plugin.pkg`; a raised script exits non-zero
      with empty stdout and a `config-invalid` whose message carries the traceback; the expired
      budget is `channel-client-too-slow`, a missing REPL interface and an unopenable port are
      `channel-offline`, an unknown board is `channel-not-found`, and an older daemon is
      `ipc-unavailable` naming `device.run`; a truncated run reports `truncated: true` in both modes;
      `--json` prints exactly one object whose members are the six fixed names, and text mode prints
      the same facts; a bad `--device` fails before any daemon is started.
      Verify: `cargo test -p hand --test plugin_run`

## 4. Documentation and the whole workspace

- [x] 4.1 Correct the discovery statement in `doc/design.md` that called interface 0 "not a
      discovery interface", document `plugin run` beside `plugin info` (which script is chosen and
      why, the raw-REPL exchange, the 5 s budget, stdout and stderr apart, no soft reset), and add
      the command to `README.md`'s list.
      Verify: `cargo doc --workspace --no-deps --document-private-items && rg -n "plugin run" README.md doc/design.md`

- [x] 4.2 Whole-workspace gate on the finished snapshot: formatting, lints, every test, and the
      strict spec validation.
      Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && openspec validate --all --strict`
