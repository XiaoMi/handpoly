# Tasks

## 1. Shared contracts and configuration

- [x] 1.1 Add channel method/notification names, request and result types, channel states, the four channel error kinds, and workspace base64 support in `crates/contracts`; verify exact field names, base64 binary round trips, error strings, and unchanged protocol version with `cargo test -p hand-contracts`.
  Verify: `cargo test -p hand-contracts`.
- [x] 1.2 Add shared canonical-channel and tail parsing with the agreed `serial:0..3`, `all`, byte, `k`, and `M` forms; verify malformed canonical names and tail values fail before I/O with focused contract tests.
  Verify: `cargo test -p hand-contracts`.
- [x] 1.3 Implement the separate per-DUT channel-configuration projection, defaults, aliases, serial settings, line endings, buffer capacities, and atomic validation described in design D2; verify valid identity-only files, aliases that cannot bypass canonical validation, every invalid field, duplicate aliases/channels, and unrelated extension fields with daemon unit tests and public rustdoc.
  Verify: `cargo test -p hand-daemon`.

## 2. Attribution, capture, and channel state

- [x] 2.1 Implement the pure single-board CH344 attribution projection and explicit `{0,2,4,6}` locator mapping in `crates/daemon`; verify shuffled port order, changed tty names, repeated CH344 serials, identical-report collapse, missing/duplicate/unexpected interfaces, multiple boards, and no-port-opening-on-ambiguity with fake `SerialPortInfo` tests.
  Verify: `cargo test -p hand-daemon`.
- [x] 2.2 Implement the bounded 64 KiB-chunked capture ring and absolute cursors; verify empty reads, exact capacity, wrap order, all tail sizes, and memory bounds with ring unit tests and rustdoc.
  Verify: `cargo test -p hand-daemon`.
- [x] 2.3 Add the serial worker boundary and manager reconciliation with one-second polling, command-triggered refresh, independent port workers, and blocking I/O off Tokio; verify open/read/write failures, occupied-port retry, board/bridge loss, conflicting-snapshot close/offline/ring-retention, conflict-clear and same-board recovery, replacement `hw_id` isolation, and configuration restart behavior with fake-backend daemon tests.
  Verify: `cargo test -p hand-daemon`.
- [x] 2.4 Add cursor-based subscriptions with atomic replay/live handoff and bounded per-attachment queues; verify concurrent attachments, detach isolation, offline attach/resume, no duplicate or missing boundary bytes, and fixed-4-MiB `channel-client-too-slow` isolation with deterministic manager tests.
  Verify: `cargo test -p hand-daemon`.

## 3. Daemon IPC and streaming

- [x] 3.1 Extend daemon dispatch for `channel.list`, `channel.read`, and `channel.send`, including DUT/alias resolution, daemon-side tail validation, line-ending application, exact results, and structured errors; verify each method and all pre-stream failure paths with fake-manager IPC tests and the existing daemon suite.
  Verify: `cargo test -p hand-daemon`.
- [x] 3.2 Implement `channel.attach` acknowledgement, ordered `channel.data` delivery, client `channel.input`, dedicated-connection restrictions, and closure cleanup; verify full-duplex binary round trips, replay ordering, concurrent clients, malformed notifications, and existing two-request/normal-connection behavior with async IPC tests.
  Verify: `cargo test -p hand-daemon`.

## 4. CLI commands and rendering

- [x] 4.1 Add the `channel ls/read/attach/send` clap tree with `--dut`, `--tail`, `--record`, `--raw`, and `--json` exactly as specified; verify help shape, text/raw mutual exclusion, malformed tail/hex rejection, and no endpoint creation on parser failures with CLI integration tests.
  Verify: `cargo test -p hand`.
- [x] 4.2 Implement parameterized client calls plus `ls`, `read`, and `send` table/raw/JSON rendering through the lazy-daemon path; verify exact JSON shapes, canonical names for aliases, empty-list success, raw read bytes, sent-byte counts, structured errors, and no partial output with stand-in-endpoint tests.
  Verify: `cargo test -p hand`.
- [x] 4.3 Implement the blocking full-duplex attach client, stdin notifications, raw stdout, JSONL stdout, and raw recording; verify replay-then-live output, stdin without line-ending changes, record truncation and contents, `--json --record`, multiple-client detach behavior, broken pipes, and mid-stream errors with stand-in-endpoint integration tests.
  Verify: `cargo test -p hand`.

## 5. Documentation and integrated verification

- [x] 5.1 Update `doc/design.md` sections 1.3 and 2 with the single-board attribution model, explicit interface mapping, channel commands, bounded streaming behavior, and first-version mux/download limitations; verify the document no longer claims CH344 serial identifies a HAND board and remains consistent with the change spec.
  Verify: `! rg -n 'serial_number.*identifies the board' doc/design.md && awk '/^## 2\./,/^## 3\./' doc/design.md | rg -q 'exactly one distinct online HAND' && awk '/^## 2\./,/^## 3\./' doc/design.md | rg -q 'fixed 4 MiB' && awk '/^## 2\./,/^## 3\./' doc/design.md | rg -qi 'mux-aware'`.
- [x] 5.2 Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, and `cargo doc --workspace --no-deps --document-private-items`; verify all complete without warnings or regressions and run `openspec validate add-channel-management --strict`.
  Verify: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets && cargo test --workspace && cargo doc --workspace --no-deps --document-private-items && openspec validate add-channel-management --strict`.
- [x] 5.3 Perform the single-board real-CH344 acceptance checklist from design D8 using isolated config/runtime/state directories; verify all four interface mappings with distinguishable bytes, capture without clients, repeated read, two attachments, raw send, recording, occupied-port retry, and board/bridge recovery, and record any platform not actually tested rather than claiming it.
  Verify: execute the real-board acceptance checklist with isolated environment directories and record the commands and proof lines in the task report.
