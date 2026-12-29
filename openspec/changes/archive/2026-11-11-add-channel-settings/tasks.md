# Tasks

## 1. Write path

- [x] 1.1 (the directory-wide gate this describes was superseded by 6.1; the writer, merge, ordering, change-detection warning and single write stand) Add the writer to `crates/daemon/src/channel/config.rs` and export it: one entry point taking the configuration directory, an optional `--dut` selector, the channel token and the settings to write. It loads the whole directory first, resolves the DUT file (alias or `hw_id`, or the sole file) and the token (canonical or an alias that DUT declares), merges only the named keys into that file's JSON while keeping every other value and its key order, revalidates the rendered document with the loader's own rules, records `mtime` and size while reading and compares them again just before writing, then renders the whole document once and writes it with `open(truncate)` plus a single `write` — no temporary file, no rename, no retry. A document the loader rejects is never written; a value the parser rejects never reaches the writer (the parser reports it), a directory or file failure is `config-invalid`, and a missing or unmatched DUT or channel is `channel-not-found`. Enable `serde_json`'s `preserve_order` in the workspace. Unit tests: new entry, existing entry with unnamed fields and other channels and unknown members preserved, key order preserved, alias token, a matching selector by alias and by `hw_id`, sole file without a selector, ambiguous selection, an invocation with several faults reporting the directory failure, unmatched selector, no file, unknown channel, unreadable or invalid target file, directory-level failure, invalid value, the rendered result reloading to the written settings, and the change-detection warning.

  Verify: `TMPDIR=/tmp/t cargo test -p hand-daemon --lib channel::config && cargo clippy -p hand-daemon --all-targets && rg -n 'preserve_order' Cargo.toml && cargo build --locked`

- [x] 1.2 Make the daemon degrade instead of failing: keep the last whole-directory `ChannelConfiguration` that validated, write one `WARN` line per distinct failure message through the `Diagnostics` sink and re-arm it on a successful load, reconcile with the retained configuration (the defaults before any valid load) while still enumerating and attributing fresh ports, stop recording a fatal configuration error so `ls`, `read`, `attach` and `send` keep answering, and expose the retained message for the list result. `device.list`, enumeration failures, attribution failures, leases and lent channels keep their current behaviour. Update every test that pinned the old `config-invalid`-for-all-commands rule and add tests for: an invalid edit after a valid load keeps the last settings and aliases, an invalid configuration at start answers with defaults, the same message logs once, and a repeated failure after a recovery logs again.

  Verify: `TMPDIR=/tmp/t cargo test -p hand-daemon --lib channel::manager && TMPDIR=/tmp/t cargo test -p hand-daemon --test serve_channel && TMPDIR=/tmp/t cargo test -p hand-daemon --test serve_device`

- [x] 1.3 Add `hand channel set` to `crates/hand/src/cli.rs` with `--baud`, `--data-bits`, `--parity`, `--stop-bits`, `--flow-control`, `--line-ending <lf|cr|crlf|none>`, `--buffer-bytes`, `--dut` and `--json`, at least one setting required and values rejected by the parser before any file is read; render `dut`, `channel`, `file` and any warning as indented text with the warning on stderr, or one JSON object; map failures to the existing error kinds. Add CLI tests over a temporary `XDG_CONFIG_HOME`: a written document, only the named field changed, key order kept, the default and `--json` output, exit statuses, the change-detection warning, and failures leaving the file byte-identical. Add the subcommand to the `channel` help and `after_help` text.

  Verify: `TMPDIR=/tmp/t cargo test -p hand --test channel_commands && TMPDIR=/tmp/t cargo test -p hand --test cli_shape && cargo build -p hand && ./target/debug/hand channel set --help | rg -n 'baud|line-ending'`

- [x] 1.4 Carry the configuration warning to the user: add an optional `warning` member to the `channel.list` result in `crates/contracts/src/channel.rs` (`skip_serializing_if`, no `null`, protocol `1` unchanged), fill it in the daemon's `channel.list` handler from the manager, and render it in `crates/hand/src/output.rs` as one stderr line in the default mode while `--json` passes the object through unchanged. Tests: the member is absent when the last load validated, present after a failed one, text mode keeps stdout to the table, and existing JSON shape tests still pass.

  Verify: `TMPDIR=/tmp/t cargo test -p hand-contracts --lib channel && TMPDIR=/tmp/t cargo test -p hand --test output_modes && TMPDIR=/tmp/t cargo test -p hand --test channel_commands`

## 2. End to end

- [x] 2.1 Cover the pair against a real daemon and a real file: a valid configuration whose settings change through `channel set` reaches the running daemon on its next reconciliation; a broken edit after that keeps the channel commands answering from the last valid configuration, puts one warning naming the file in the daemon log, and makes `hand channel ls` show it on stderr and as `warning` with `--json`; a half-written file is reported the same way and `set` refuses to touch it. Do not weaken the existing lease and reservation coverage.

  Verify: `TMPDIR=/tmp/t cargo test -p hand-daemon --test serve_channel && TMPDIR=/tmp/t cargo test -p hand --test channel_commands`

## 3. Documentation

- [x] 3.1 Document the command in `README.md` (usage, the settings it writes, that it works offline, that writes take no lock and are not atomic, and the change-detection warning) and the behaviour in `doc/design.md` (§2 configuration bullets: `channel set` writes and validates, a broken file is a warning the last valid configuration survives, the warning reaches `channel ls`, defaults before any valid load). Extend the `channel` help text in `crates/hand/src/cli.rs` without adding any other surface.

  Verify: `rg -n 'channel set' README.md doc/design.md crates/hand/src/cli.rs && cargo build -p hand && ./target/debug/hand channel --help | rg -n 'set'`

## 4. Gates

- [x] 4.1 Run the full quality gate and confirm no unrelated file changed.

  Verify: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets && TMPDIR=/tmp/t cargo test --workspace && cargo doc --workspace --no-deps --document-private-items && openspec validate add-channel-settings --strict && git status --short`

`Cargo.lock` is part of this change: `preserve_order` brings `indexmap`, and
`--locked` must keep building.

## 5. Gate 2 nits

- [x] 5.1 Fix the three code and doc nits: `doc/design.md` still says an invalid or duplicate channel entry fails all channel commands as `config-invalid` and must say the daemon warns and keeps the last valid configuration; a `--dut` selector that matches one file's alias and another file's `hw_id` must fail as `config-invalid` naming both instead of taking the first match; and `set`'s rendered-document validation must reuse the loader's own validation instead of repeating its body, so the two cannot drift.

  Verify: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets && TMPDIR=/tmp/t cargo test -p hand-daemon --lib channel::config && TMPDIR=/tmp/t cargo test -p hand-daemon --lib channel::manager && TMPDIR=/tmp/t cargo test -p hand --test channel_commands && rg -n 'warns and keeps|last valid' doc/design.md`

## 6. Single-file validation (human ruling)

- [x] 6.1 Gate `channel set` on the target file only: resolving the selector must tolerate broken siblings (skip a file that does not parse, has an invalid field, or repeats another file's identity) and must not fail the command because of them; a sole-file invocation counts only resolvable files; the selector is still checked before the target, the target is still parsed as a DUT file and refused as `config-invalid` when it cannot be, and the rendered document is still validated with the loader's per-file rules before the single write. No temp file, no lock, last writer wins, and the daemon side (last valid whole-directory configuration, one WARN per distinct message, `channel ls` warning on stderr and in `--json`) is unchanged. Convert the unit tests that pinned the directory-level refusal and add: a broken sibling does not block, an identity-repeating sibling does not block, a sole resolvable file among broken siblings is used, the selector is checked before a broken target, and the target is still refused.

  Verify: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets && TMPDIR=/tmp/t cargo test -p hand-daemon --lib channel::config && TMPDIR=/tmp/t cargo test -p hand-daemon --lib channel::manager && TMPDIR=/tmp/t cargo test -p hand --test channel_commands && TMPDIR=/tmp/t cargo test -p hand-daemon --test serve_channel && openspec validate add-channel-settings --strict`

- [x] 6.2 Make the `channel ls` warning coverage host-independent: `channel_ls_reports_a_broken_file_from_a_real_daemon` fails as soon as a real HAND board is enumerable, because the daemon then answers the spec-correct `channel-attribution-ambiguous` instead of the bare-host result the test expects. Drive the CLI warning instead through the stand-in endpoint the other `channel_commands` tests use (an answer carrying `warning`), keep the daemon side covered by `serve_channel`'s fake-enumerator round trip, and keep asserting both modes: the stderr line with stdout still the table, and the optional `--json` member. Do not weaken the daemon-side assertions and do not skip silently.

  Verify: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets && TMPDIR=/tmp/t cargo test -p hand --test channel_commands && TMPDIR=/tmp/t cargo test -p hand-daemon --test serve_channel && TMPDIR=/tmp/t cargo test --workspace`
