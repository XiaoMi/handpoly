# Tasks

## 1. Contracts and dependencies

- [x] 1.1 Add `serialport` with USB interface/location metadata features to `hand-daemon` and `tabled` to `hand`, keeping dependency ownership in the crates that use them.
  Verify: `cargo check --workspace && cargo tree -p hand-daemon --depth 1 | rg 'serialport' && cargo tree -p hand --depth 1 | rg 'tabled'`
- [x] 1.2 Add `Device`, `DeviceList` and `METHOD_DEVICE_LIST` to `hand-contracts`, pinning exactly the four device fields, top-level `devices` array and literal method name in serde tests named `device_contract_*`.
  Verify: `cargo test -p hand-contracts device_contract -- --nocapture && cargo test -p hand-contracts device_contract -- --list | rg -q 'device_contract.*: test'`
- [x] 1.3 Add `config-invalid`, `device-discovery-failed` and domain-error code `-32000` without changing existing protocol kind/code pairings, with wire regressions in tests named `error_contract_*`.
  Verify: `cargo test -p hand-contracts error_contract -- --nocapture && cargo test -p hand-contracts error_contract -- --list | rg -q 'error_contract.*: test'`

## 2. Daemon discovery

- [x] 2.1 Implement the XDG/HOME identity-directory resolver and minimal JSON loader with required unique `alias`/`hw_id`, ignored extension fields and named-file `config-invalid` failures; `identity_config_*` tests must cover valid input, absent directory, malformed JSON, invalid fields, unreadable input, duplicate alias and duplicate hardware ID.
  Verify: `cargo test -p hand-daemon identity_config -- --nocapture && cargo test -p hand-daemon identity_config -- --list | rg -q 'identity_config.*: test'`
- [x] 2.2 Implement serial-port metadata projection accepting only HAND VID `2e8a`, PID `0009`, control interface `2` and a valid 16-uppercase-hex serial; `usb_projection_*` tests must reject REPL interface `0`, CH344/unrelated ports, missing/malformed serials and duplicate interface reports without opening a port.
  Verify: `cargo test -p hand-daemon usb_projection -- --nocapture && cargo test -p hand-daemon usb_projection -- --list | rg -q 'usb_projection.*: test'`
- [x] 2.3 Implement pure configured/implicit reconciliation and deterministic sorting; `reconcile_devices_*` tests must cover configured online/offline, implicit online, no duplication, physical-DUT-independent identity and stable output under shuffled input.
  Verify: `cargo test -p hand-daemon reconcile_devices -- --nocapture && cargo test -p hand-daemon reconcile_devices -- --list | rg -q 'reconcile_devices.*: test'`
- [x] 2.4 Connect production discovery to fresh configuration loading and `serialport::available_ports()` on every call, mapping enumeration faults to `device-discovery-failed`; fake-driven `fresh_discovery_*` tests must observe different results on consecutive calls and prove there is no cached result.
  Verify: `cargo test -p hand-daemon fresh_discovery -- --nocapture && cargo test -p hand-daemon fresh_discovery -- --list | rg -q 'fresh_discovery.*: test'`
- [x] 2.5 Document the identity-file location/format, control-interface filter and no-control-link boundary under an exact `## 3. Device Discovery` heading in `doc/design.md`, using the `front-lock` / `05B8FFD649769855` JSON example covered by an `identity_config_valid_file` test.
  Verify: `cargo test -p hand-daemon identity_config_valid_file -- --nocapture && cargo test -p hand-daemon identity_config_valid_file -- --list | rg -q 'identity_config_valid_file.*: test' && rg -n '^## 3\. Device Discovery$' doc/design.md && rg -nF '${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/' doc/design.md && rg -nF 'hw_id' doc/design.md && rg -nF 'device.list' doc/design.md && rg -nF 'control interface' doc/design.md && rg -nF '"alias": "front-lock"' doc/design.md && rg -nF '05B8FFD649769855' doc/design.md`

## 3. IPC and structured failures

- [x] 3.1 Dispatch parameter-free `device.list` through an injectable discovery boundary, returning shared `DeviceList` results or `-32000` with structured domain data; `device_list_ipc_*` serve tests must cover success, both domain errors, unknown methods and a changed second snapshot.
  Verify: `cargo test -p hand-daemon device_list_ipc -- --nocapture && cargo test -p hand-daemon device_list_ipc -- --list | rg -q 'device_list_ipc.*: test'`
- [x] 3.2 Preserve daemon `error.data` through the hand client while keeping local transport/decode failures as `ipc-unavailable`; `daemon_error_preservation_*` tests must prove kind, message and hint survive, and existing daemon lifecycle suites must stay green.
  Verify: `cargo test -p hand daemon_error_preservation -- --nocapture && cargo test -p hand daemon_error_preservation -- --list | rg -q 'daemon_error_preservation.*: test' && cargo test -p hand --test daemon_start -- --nocapture && cargo test -p hand --test daemon_status_stop -- --nocapture && cargo test -p hand --test recovery -- --nocapture`

## 4. CLI command and rendering

- [x] 4.1 Add `hand device list [--json]` to clap with no `--dut`, `--target` or configuration flags; CLI-shape tests must cover help/resolution and exit `2` before endpoint creation for malformed invocations and unimplemented `hand status`.
  Verify: `cargo test -p hand --test cli_shape -- --nocapture`
- [x] 4.2 Extract and reuse the lazy ensure-running path for `device list` without printing intermediate daemon status; new `device_list_lazy_*` tests plus existing lifecycle tests must cover already-running, spawned and recorded-endpoint-mismatch paths.
  Verify: `cargo test -p hand --test device_list device_list_lazy -- --nocapture && cargo test -p hand --test device_list device_list_lazy -- --list | rg -q 'device_list_lazy.*: test' && cargo test -p hand --test daemon_start -- --nocapture && cargo test -p hand --test daemon_status_stop -- --nocapture && cargo test -p hand --test recovery -- --nocapture`
- [x] 4.3 Render one JSON object or one `DUT`/`HW_ID`/`ONLINE`/`SOURCE` table through the broken-pipe-safe output path, with `No devices found.` for an empty default result; stand-in-daemon tests must cover both modes, ordering, empty results and empty stdout on structured failure.
  Verify: `cargo test -p hand --test device_list -- --nocapture && cargo test -p hand --test output_modes -- --nocapture`

## 5. End-to-end acceptance

- [x] 5.1 With the connected board and isolated runtime/state/config directories, accept exactly one implicit `05B8FFD649769855` entry in JSON and table output, then add/remove a temporary alias and accept configured/implicit reconciliation on the next invocation with an unchanged daemon PID.
  Verify: `bash -eu -o pipefail -c 'tmp=$(mktemp -d); export XDG_RUNTIME_DIR="$tmp/run" XDG_STATE_HOME="$tmp/state" XDG_CONFIG_HOME="$tmp/config"; trap "cargo run -q -p hand -- daemon stop >/dev/null 2>&1 || true; rm -rf \"$tmp\"" EXIT; out=$(cargo run -q -p hand -- device list --json); pid_before=$(cargo run -q -p hand -- daemon status --json | python3 -c "import json,sys; print(json.load(sys.stdin)[\"pid\"])"); expected="{\"devices\":[{\"dut\":\"05B8FFD649769855\",\"hw_id\":\"05B8FFD649769855\",\"online\":true,\"configured\":false}]}"; python3 -c "import json,sys; assert json.loads(sys.argv[1]) == json.loads(sys.argv[2])" "$out" "$expected"; cargo run -q -p hand -- device list | rg "05B8FFD649769855.*yes.*implicit"; mkdir -p "$XDG_CONFIG_HOME/hand/devices"; printf "%s\n" "{\"alias\":\"bench-lock\",\"hw_id\":\"05B8FFD649769855\"}" > "$XDG_CONFIG_HOME/hand/devices/bench.json"; out=$(cargo run -q -p hand -- device list --json); expected="{\"devices\":[{\"dut\":\"bench-lock\",\"hw_id\":\"05B8FFD649769855\",\"online\":true,\"configured\":true}]}"; python3 -c "import json,sys; assert json.loads(sys.argv[1]) == json.loads(sys.argv[2])" "$out" "$expected"; rm "$XDG_CONFIG_HOME/hand/devices/bench.json"; out=$(cargo run -q -p hand -- device list --json); expected="{\"devices\":[{\"dut\":\"05B8FFD649769855\",\"hw_id\":\"05B8FFD649769855\",\"online\":true,\"configured\":false}]}"; python3 -c "import json,sys; assert json.loads(sys.argv[1]) == json.loads(sys.argv[2])" "$out" "$expected"; pid_after=$(cargo run -q -p hand -- daemon status --json | python3 -c "import json,sys; print(json.load(sys.stdin)[\"pid\"])"); test "$pid_before" = "$pid_after"; printf "hardware acceptance PASS: hw_id=05B8FFD649769855 daemon_pid=%s\n" "$pid_after"'`
- [x] 5.2 Run all quality and scope gates, leaving the connected board's power/mux/flash state untouched and reporting the pre-existing `doc/requirements.md` separately in the final status review.
  Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && sh .githooks/pre-commit && openspec validate add-device-management --strict && git diff --check && git status --short`

## 6. Code review follow-up

- [x] 6.1 Enforce the parameter-free `device.list` contract by accepting omitted or explicit-null `params` and rejecting any other `params` as `invalid-request`, with `device_list_ipc_*` regressions for omitted, null and non-null parameters.
  Verify: `cargo test -p hand-daemon device_list_ipc -- --nocapture && cargo test -p hand-daemon device_list_ipc -- --list | rg -q 'device_list_ipc.*: test'`
- [x] 6.2 Record in `doc/design.md` that disabling serialport default features selects Linux sysfs enumeration instead of libudev and avoids that system dependency, while retaining the required USB metadata.
  Verify: `rg -nF 'sysfs' doc/design.md && rg -nF 'libudev' doc/design.md && cargo tree -p hand-daemon --depth 1 | rg 'serialport'`
- [x] 6.3 Bound the synchronous-discovery assumption with a source comment at the daemon dispatch site, noting the single-thread runtime and that future slow hardware work must move off it.
  Verify: `rg -n 'single-thread|current-thread' crates/daemon/src/server.rs && rg -nF 'slow hardware' crates/daemon/src/server.rs && cargo check --workspace`

## 7. Rust comment quality

- [x] 7.1 Resolve every nit N1–N14 in `/tmp/team/add-device-management-comment-audit.md`: make module/item docs match actual behavior, complete error and synchronous-trait contracts, correct taxonomy/examples, remove restated or over-broad prose, and clarify the `device` group help; change no runtime behavior and update only an affected help assertion if needed.
  Verify: `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps && RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && git diff --check`
- [x] 7.2 Close final review nits FW1/FW2: make the sibling `status`/`stop` output `# Errors` docs include stdout write failures, and make the identity module distinguish file naming from directory-path and unresolvable-home failures without changing behavior.
  Verify: `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps && RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items && cargo fmt --check && cargo test --workspace && git diff --check`
