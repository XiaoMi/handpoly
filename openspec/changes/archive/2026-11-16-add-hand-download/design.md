# Design — add-hand-download

## D1. Shape: one CLI command, no daemon surface

`hand download` is a host orchestration: file and configuration rules on the CLI
side, one lease and up to two `device.run` calls through the existing IPC, and one
child process. Nothing about the board changes, so no IPC method, no board protocol
method, no `ErrorKind`, no package format and no firmware moves. The command lives in
`crates/hand/src/download.rs`, beside `call.rs` and `setup.rs`, and is dispatched from
`cli.rs` like them. `LeaseSession` already exists in `client.rs` and is complete; this
change gives it its first in-tree caller and removes the three `#[allow(dead_code)]`
attributes whose stated reason ("no in-tree caller yet", "lands in a later change")
this change removes.

## D2. Where the document comes from: a fatal loader for one DUT

The CLI must know three things the daemon's configuration snapshot knows: which file
declares the selected DUT, which `plugin` document that file names, and the merged
channel settings (so the effective `baud_rate` follows the same DUT-over-plugin-over-
115200 rule). Restating identity and merge rules in the CLI would drift, and calling
them over IPC would need a new method.

So `hand_daemon::channel::config` gains one host-side function:

```rust
pub struct DutProduct {
    pub file: PathBuf,          // the configuration file that declares the DUT
    pub plugin: Plugin,         // that file's plugin document, loaded
    pub dut: DutChannels,       // its four merged channel settings
}

pub fn product_dut(directory: &Path, hw_id: &str) -> Result<DutProduct, DiscoveryError>;
```

It reuses the loader's own pieces - `configuration_files`, `identity::read_file`, the
document decode, `Plugin::load` and `build` - for the one file whose identity declares
`hw_id`. It differs from discovery in exactly one way: a missing `plugin` member, a
`plugin` that is not a string, and a document that fails to load are fatal
(`config-invalid` naming the file), where `load` degrades them to a warning. That is
the difference the command needs: a call may fall back to the board's package, a
download may not. Because the standing requirement states one fatal consumer
(`hand device setup`) and the loader's degradation for every other read, this change
modifies that requirement to name `hand download` as the second consumer rather than
leaving the new policy outside the spec.

## D3. Selection

`identity::load(directory)` runs first, so a broken sibling file fails the command as
`config-invalid` naming it - the same rule `device.list` applies, and the reason a
half-broken bench never flashes the wrong board.

- `--device` matches `alias` first, then `hw_id`; no match is `channel-not-found`
  naming the selector. Alias-first keeps a legal alias that looks like a hardware ID
  addressable (`hand call`'s rule, reused).
- Without `--device`: one configured DUT is selected directly and no daemon is
  contacted. Zero is `channel-not-found` naming the configuration directory. Several
  ask `device.list` and keep `configured && online` entries: zero is
  `channel-not-found`, one is selected, several are `channel-attribution-ambiguous`
  naming the candidates. An unconfigured online board never qualifies, because a
  download needs a document.

`DeviceList`'s `configured` flag is the daemon's attribution answer, so this reuses
the one place that reconciles files with enumeration instead of re-reading USB
metadata in the CLI.

## D4. Order of the precheck

Parse (exit 2) → `--target` refusal → identity load and selection → `product_dut` and
`download` block → image → hooks → channel and baud rate → `channel.list` state check
→ `LeaseSession::lend` → pre-hook → child → post-hook → release.

The order is observable and testable: local faults never open a socket, `--target`
and every document/image fault reach no daemon at all, and the channel-list check (the
first step that always needs a daemon) comes after every local rule. `device.list` is
contacted only in the one branch that needs it, so a single-DUT bench still fails
locally without starting a daemon.

The CLI starts the daemon through `cli::device_endpoint()`, which already implements
the lazy-start rule; `LeaseSession::connect` then opens the lease connection on the
same endpoint.

## D5. Image resolution

`<IMAGE>` is resolved against the working directory (`current_dir()`), and wins over
`download.image`, which the loader already joined to the document's directory. If the
chosen path is relative it is joined to the working directory, so the reported `image`
is absolute whether it came from argv, a relative document or an absolute document.
`..` is left in place: the OS resolves it, and normalising would rewrite a path the
author wrote. Then `metadata` decides existence, `is_file()` decides the kind, and an
`open` decides readability - a directory passes `metadata` and fails `is_file`, a
mode-000 file passes both and fails `open`. Every failure is `config-invalid` naming
that path. The loader's own rule (never stat a document's `image`) is unchanged; only
this command reads it.

## D6. Channel and baud rate

`download.channel` is resolved with `CanonicalChannel::parse` first, then against the
document's own `channels` entries: exactly one entry must declare that alias, which the
plugin loader already guaranteed, so the lookup cannot be ambiguous. The canonical name
- not the alias - travels in `channel.lend`, so the daemon's answer carries the
canonical `ChannelLeasePort`.

The effective `baud_rate` comes from `product_dut().dut.settings(channel).serial`,
which is the loader's merge: DUT file entry, else document entry, else 115200. Using
the merged settings rather than re-merging in the CLI is what keeps `{baud_rate}` and
the port's actual line settings the same number.

The `channel.list` row for that DUT and channel must exist: no row is
`channel-not-found` (the daemon's snapshot does not carry the channel this document
names, usually because the DUT is not bound). `offline` is `channel-offline` before
the lend. This is a command rule, not a change to leasing: `channel-management` §4.2
still allows lending an offline channel, and the CLI simply refuses to lend a port the
programmer could not open. A `lent` row is not pre-judged - the lend is what reports
`channel-lent`, and repeating its conflict check in the CLI would race the daemon.

## D7. Lease, rendering and order

One `LeaseSession`, one `channel.lend` with `dut: Some(hw_id)`,
`channels: [canonical]`, `holder: "download"`. The answer's single
`ChannelLeasePort.port` fills `{port}`; `{baud_rate}` and `{image}` are known before
the lend, but rendering happens once, after it, so every element is substituted in one
pass and no partially rendered argv can be observed. Rendering is textual replacement
of the three placeholder spellings the loader admitted; argv[0] is the program and the
rest are arguments, with no shell.

Order: pre-hook (`device.run` with `device: Some(lease.hw_id)`, the resolved name),
child, post-hook. Using the lease's `hw_id` rather than the selector means the hook
runs on the board whose port was lent even when the operator spelled an alias.

## D8. Hooks: declared names and the script's convention

A declared name is used as written, whatever the script contains: the document is
authoritative, and a product that names a hook its script lacks gets the board's
failure, not a silent skip. An undeclared hook falls back to the convention the brief
settles: read `plugin.script()` as UTF-8 and look for a line that begins, at column
zero, with `def pre_download(` / `def post_download(`. A line starting at column zero
is what "top-level" means in Python's own terms; an indented definition is a method or
a nested function and is ignored. The search is textual on purpose - a Python parser
would have to agree with the board's MicroPython version about syntax, while
`def NAME(` at column zero is exactly the spelling both accept.

The hook's own output is discarded: the block's hooks are preparation and cleanup, and
the ten reported members describe the programmer. A failed hook is forwarded with the
daemon's kind, which is the same failure a `hand call` of that function would report.

Reading the script happens only for the hooks that were undeclared; a document that
declares both hooks never opens the script beyond what the loader already did.

## D9. The child process

`Command::new(&argv[0]).args(&argv[1..]).stdin(Stdio::null())`, stdout and stderr
piped. Two threads drain them concurrently, each copying every chunk to the CLI's
stderr in text mode and both keeping a rolling last 1 MiB in both modes: a rolling
buffer keeps the tail a failure message needs, while an unbounded one would let a
verbose programmer grow the process without limit. A 1 MiB cap matches `hand call`'s
own capture bound, so the repository has one such number.

Text mode streams to the CLI's stderr, not stdout, because stdout carries the payload
object/table (`cli-conventions`: stdout carries payload only). The child sees a closed
stdin, so a programmer that waits for input cannot hang the command behind a pipe
nobody types into; it sees EOF.

Spawn failure is a local fault (`config-invalid` naming the program): the argv is
product data and a missing tool is the document's problem, not a board failure. A
non-zero exit or a signal death is `device-provision-failed`: the flash operation the
command was asked to perform did not happen, and that kind already means "the board
operation failed" without adding a kind. The message carries the status and the last
2000 bytes of each stream that produced anything, which is what a flash tool's final
error line needs. The post-hook never runs after a failed child: cleanup assumes the
flash succeeded.

## D10. Release and failure precedence

`release` runs on every path the command reaches after a lease was acquired,
including spawn failure, a failed child and a failed hook, and exactly once. The first failure wins: a failed
child plus a failed release reports the child, because that is the failure the
operator must act on; a successful run whose release fails reports the release failure
(the channel is still lent, and that is the operator's next problem). A release
transport failure maps to `ipc-unavailable`, a daemon payload keeps its own kind -
the same mapping `cli::device_call` already applies.

Dropping the `LeaseSession` also releases the lease through the daemon's
connection-cleanup path, so a path the process never reaches - a panic, SIGINT,
SIGTERM - cannot leave a port lent either, which is why the requirement scopes the
explicit release to the paths the command reaches; the
explicit release is what makes the success path observable and the channel capturing
again before the next command.

## D11. Output

`--json` prints one object, members in the order the requirement fixes: `dut`,
`hw_id`, `channel`, `port`, `image`, `pre_download`, `post_download`, `exit_code`,
`stdout`, `stderr`. The text mode prints the same eight facts as `name: value` lines -
`-` for a skipped hook, matching `output::optional`'s existing spelling - and omits
the captured bodies because they were already streamed to stderr. Nothing is printed
until release succeeded, so a failure never emits a partial object.

## D12. Tests

- `channel/config.rs` unit tests: `product_dut` finds the file by declared identity
  (not by name), merges the DUT entry over the document entry for `baud_rate`, is
  fatal on a missing `plugin`, a non-string `plugin` and a broken document, and leaves
  a sibling file's fault to the sibling (the function reads only the selected file).
- `crates/hand/tests/download.rs`, against the stand-in: parser rejections (exit 2),
  `--target`, every local fault (no `download`, no image, bad image, unreadable
  document, no configured DUT, unmatched selector), selection branches, offline
  channel before a lend, convention versus declared hooks, the full request order,
  a failing child (release still requested, no post-hook), a failing pre-hook, a
  failed release, and both output modes. The stand-in records every request, so the
  order is asserted, not inferred.
- `crates/hand/tests/common/mod.rs` gains scripted answers for `device.list`,
  `channel.list`, `channel.lend` and `channel.release`, and serves several requests on
  one connection, which the lease connection needs.
- Bench acceptance (task 2.1) runs the command on the attached board with the BL618D
  DUT and records the transcript.

## D13. Docs

`README.md`'s capability list gains the command beside `hand call`; `doc/design.md`
gains one bullet describing the order, selection, hooks and failure mapping, and §4.4
records that a lease may now outlive one request while an external programmer runs
(`hand download` is that caller). The channel-leasing rules themselves are unchanged.

## Risks

- **Duplicated decision: which board a bare command means.** `hand call` resolves the
  default board inside the daemon; `hand download` resolves it in the CLI, because it
  needs the DUT's file before it can build any request. Different code, same intent;
  a future change to "the only board" moves two places. Accepted for now: the CLI
  path needs configuration before IPC, and moving selection into a new daemon method
  is out of scope.
- **`product_dut` is a second fatal path over the loader.** Discovery degrades and this
  fails; the two share every helper but differ in policy, so a future rule added to
  `load` must be considered for both. Recorded here and in the function's rustdoc.
- **A flash tool that hangs keeps the channel lent.** The command sets no deadline
  (matching `hand call` and `device setup`); Ctrl-C drops the `LeaseSession`, whose
  connection close releases the lease, which is the recovery.
- **Text mode mixes progress into stderr.** A caller parsing stderr sees
  human progress; the structured failure remains one JSON object, and the payload
  stays on stdout, so this is the pre-existing convention rather than a new dialect.
