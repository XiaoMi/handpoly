# Design: write channel settings and tolerate a broken file

## D1 Scope and boundary

Two behaviours change, nothing else. `crates/daemon/src/channel/config.rs` gains
the writer, `crates/daemon/src/channel/manager.rs` stops treating an invalid
configuration as fatal and reports the warning it keeps, and
`crates/hand/src/{cli,output}.rs` gain the command and the warning rendering.
`crates/contracts/src/channel.rs` gains one optional member so the warning can
reach `channel ls --json`; protocol `1` is unchanged because the member is
optional and the daemon and CLI ship together. The configuration file format,
its location, the lease and `device.list` are untouched, so `cli-conventions`
keeps its text. `hand` already depends on `hand-daemon` (for `daemon start
--foreground`), which is what lets the CLI reuse the loader instead of growing a
second schema.

## D2 One schema

The writer lives beside the loader in `hand_daemon::channel::config` and is
exported from it. Reading, validation, the defaults, and the "unknown members
are ignored" rule therefore come from the code the daemon loads with, and a
document `channel set` accepts is exactly one the daemon accepts. The public
surface is one entry point taking the configuration directory, the optional DUT
selector, the channel token and the settings to write, returning the DUT alias,
the canonical channel, the file and an optional warning.

## D3 Command surface

`hand channel set <CHANNEL> [--dut <DUT>] [--json]` with `--baud <u32>`,
`--data-bits <5-8>`, `--parity <none|odd|even>`, `--stop-bits <1|2>`,
`--flow-control <none|software|hardware>`, `--line-ending <lf|cr|crlf|none>` and
`--buffer-bytes <N>`, at least one of them required. `<CHANNEL>` is a canonical
name or an alias that DUT declares.

- Values parse through `clap` value parsers, so a malformed value — zero baud,
  out-of-range data bits, an unknown word — is rejected through the parser's own
  diagnostics before any file is read; it carries no structured kind, exactly
  like every other argument error. `config-invalid` stays reserved for file
  content, which is the loader's business.
- `--line-ending` names four values rather than taking escapes: `lf`, `cr`,
  `crlf`, `none` (an empty string). Arbitrary byte sequences stay a hand edit.
- Aliases are not settable here: editing an alias is an identity change with its
  own uniqueness rules, and this change keeps the surface to settings.
- One setting is required; `channel set serial:0` alone is an argument error, not
  a silent no-op.

## D4 Configuration-only resolution

`set` never asks hardware and never asks the daemon, so it works with the board
unplugged and with no daemon running.

- `--dut` matches exactly one configuration file's `alias` or `hw_id`; a selector
  that matches none is `channel-not-found`, and one that matches an alias of one
  file and a `hw_id` of another is `config-invalid` naming both, because no rule
  would say which DUT the caller meant.
- Omitted, exactly one *resolvable* configuration file must exist. Zero of them
  is `channel-not-found` with a hint that a DUT file is created by hand; two or
  more is `invalid-request` naming them, because that is a choice the user has
  not made, not a broken file.
- The checks run in one order — arguments, then the selector, then the target
  file, then the channel — so an invocation with several faults always reports
  the same one.
- Only the target file gates the write. Reading the directory to resolve the
  selector tolerates broken siblings: a file that cannot be parsed, an invalid
  field, a duplicate channel or alias, or two files claiming one identity is
  skipped while resolving and never blocks. The daemon's directory-wide rules
  still exist, but they gate the daemon's own load, not this command, so a write
  may land in a directory the daemon is currently warning about.
- `set` never creates a file. A DUT file carries `alias` and `hw_id`, neither of
  which `set` takes, so there is nothing it could write into a new one.
- A target file `set` cannot parse is never overwritten: whatever an author wrote
  there is preserved, and the fix is a person's.

## D5 Write

- The file is parsed as `serde_json::Value`. The matching `channels` entry is
  found by its canonical `channel` member, created when absent, and only the
  named keys are set; the caller's alias resolves to that entry through its
  `alias` field. Every other part of the
  document — other top-level members, the other entries, the selected entry's
  unnamed fields — is carried over with its value and its position in the object.
- Key order is preserved, so the workspace enables `serde_json`'s
  `preserve_order` feature, which brings `indexmap` into `Cargo.lock`. Without it
  a rewrite would reorder a hand-written file for no reason. Whitespace and
  indentation are still normalized, because the document is re-rendered.
- The merged document is rendered once in memory and read back through the
  loader's per-file validation (`validate_text`: parse, identity, channels) before
  anything is written, so `set` cannot produce a target the daemon would reject
  on its own account. On a validation failure nothing is written.
- The write is `open(truncate)` followed by one `write` of the whole rendered
  string: no temporary file, no rename, no chunk loop. One write is not atomic —
  a reader can still catch the file between truncation and completion, and a
  failure or a killed process leaves it empty or partial. What that costs is
  stated in the spec: the daemon warns and keeps the last configuration that
  validated, and `set` refuses the broken file until someone repairs or removes
  it. Nothing retries, and no lock is taken.
- The stamp is taken when the content has been read, not before it, so the
  comparison covers every edit that lands after that instant. An edit between the
  start of the read and the stamp is not covered and is silently overwritten,
  which D9 records; stamping before the read would instead report a change for an
  edit the run already has. A difference is not an error, ends
  no run and retries nothing: the write proceeds and the result carries
  `warning: "configuration file changed on disk during this write"`, so a lost
  edit is visible instead of silent.

## D6 Daemon keeps the last valid configuration

- `State` keeps the last whole-directory configuration that validated and the
  last warning message it logged.
- A configuration load that fails as `config-invalid` no longer records a fatal
  `configuration_error`. The manager writes one line
  `<timestamp> WARN <message>` to the injected `Diagnostics` sink — the same log
  its lifecycle lines go to — and reconciles with the retained configuration, or
  with the defaults when nothing has validated yet in this process. Ports are
  still enumerated and attributed fresh, so hotplug keeps working while the file
  is broken.
- The message is the whole failure text, so it names its subject: a different
  file, a different conflict or a different invalid field changes the message and
  logs again. Only an identical message is suppressed, and a successful load
  re-arms it. Reconciliation runs every second, and an unbroken stream of equal
  lines would bury the log; a recovery is not announced, its absence is the
  signal.
- The manager also exposes the retained message, and the `channel.list` handler
  puts it in the result's optional `warning` member, which is omitted when the
  last load validated. That is what makes the warning user-visible without
  reading a daemon log.
- Nothing else changes: enumeration and attribution failures stay fatal for the
  commands that need them, `device.list` keeps failing on identity errors, and
  leases, reservations and lent channels keep their existing retention rules. A
  few untouched requirements still phrase a command as "unless a configuration
  failure blocks it"; that failure is now unreachable, so the clauses hold on
  every run, and rewriting them would widen this change without changing a
  behaviour.

## D7 Output

- `channel set`: `--json` prints one object with `dut`, `channel`, `file` and,
  only when there is something to report, `warning`. The default prints the three
  values as indented text, like `channel send`, and any warning as one line on
  stderr. Exit status is `0`; any failure keeps the structured stderr contract,
  leaves stdout empty, and exits non-zero.
- `channel ls`: with `--json` the same warning travels in the result's optional
  `warning` member; in the default mode it is one line on stderr and the table on
  stdout is untouched, so pasting JSON into a pipe never sees the notice.

## D8 Tests

- Writer unit tests in `config.rs`: new entry, existing entry with unnamed fields,
  other entries and unknown members preserved, key order preserved, alias token,
  canonical token, a matching `--dut` by alias and by `hw_id`, sole file without
  `--dut`, ambiguous selection, unmatched selector, selector checked before a
  broken target, a broken or identity-repeating sibling that does not block,
  unknown channel, unreadable or invalid target file, invalid value, the rendered
  document revalidating and the change-detection warning.
- Daemon tests: an invalid edit after a valid load keeps commands answering with
  the last settings and aliases and logs one warning naming the file; an invalid
  configuration at start answers with defaults; the same message logs once and
  logs again after a recovery; `channel ls` carries the warning (both modes);
  `device.list` behaviour is unchanged.
- CLI tests in `crates/hand/tests/`: a temporary `XDG_CONFIG_HOME` and a real
  file, asserting the written document, key order, the default and `--json`
  output, exit statuses, the change-detection warning, and that failures leave
  the file byte-identical.
- Existing tests that pinned "an invalid channel configuration fails all four
  channel commands as `config-invalid`" are updated to the new rule, and the new
  rule gets the same level of coverage they had.

## D9 Known gaps

- A write is not atomic: an interrupted or failed write, or a concurrent reader,
  can see an empty or partial file. Recovery is a hand repair or removal; `set`
  will not touch what it cannot parse.
- A running daemon learns about a written file on its next reconciliation
  (≤ 1 s); `set` does not notify it, because that would need an IPC method.
- No way to delete a channel entry or clear a setting; an omitted field means the
  default, and removing text remains a file edit.
- `--line-ending` covers four common values, not arbitrary bytes.
- `set` writes while the daemon may be warning about a sibling, so the new
  settings are not in effect until the broken sibling is fixed and a load
  validates again.
- The `(mtime, size)` comparison cannot see an edit that lands between the read
  and the stamp; the run then writes over it silently.
- Two overlapping `set` runs may both exit `0` with either or both edits lost,
  and a reader can catch an empty, partial or interleaved file; the
  change-detection warning is the only signal `set` gives.
