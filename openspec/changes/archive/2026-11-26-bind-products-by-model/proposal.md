# Proposal

## Why

A DUT is bound today by a per-user file under `%APPDATA%\hand\devices\` (or
`~/.config/hand/devices/`) that names a `plugin.json` elsewhere on the disk. That
file is a second copy of facts the board already carries: the board's own
`/product/plugin.pkg` holds the product document, and the board's `hw_id` is its
USB serial number. The copy goes stale in both directions - a board republished
from another checkout keeps answering to the old binding, and an edited local
document is silently shadowed by whatever the file happened to point at - and
nothing on the bench can be reproduced from a repository alone, because the
binding lives outside it. We hit this on a real STM32H743 bench: `hand call`
ran the board's outdated package while `hand download` refused the same board,
and only a `config-invalid` revealed that the two halves disagreed. That SWD download
also had to declare an unused UART channel solely to satisfy the old lease prerequisite;
probe-rs uses the debug probe, not any CH344 channel.

## What Changes

- **BREAKING** Remove the identity configuration directory and every DUT file.
  No DUT identity file under `%APPDATA%` or `~/.config` is read or written any more;
  daemon lifecycle/state files are unaffected.
- **BREAKING** Remove `hand channel set`. Channel settings come from the
  product document's `channels` entries (merged over built-in defaults) and
  nothing else; a bench changes them by editing `.hand/plugin.json` and
  re-running `hand device setup`.
- **BREAKING** Remove `device setup --alias` and the `alias` concept for DUTs.
  A board's `dut` is the published package's `model`; a board with no valid
  package is listed under its `hw_id`.
- Select a board by `hw_id` or by being the bench's only board; the selector
  is no longer a configured alias. Every new lease selects only a currently enumerated
  control-port board; a retained UART lifecycle never supplies a selection fallback for
  an absent board. Existing leases keep their ownership and checked release/cleanup.
  Unify the flag spelling: every command that
  selects a board takes `--device` (channel commands and `device status` change
  from `--dut`).
- Resolve the product document for `call`, `download` and a channel lease by one
  rule: the daemon reads the board's published package once per session and caches it
  in RAM; when the requesting command's working directory holds `.hand/plugin.json`
  whose `model` equals the published package's `model`, that local document (and its
  script) is used and reported as `source: local`; a mismatching `model` is
  `config-invalid` naming both models; an absent local document uses the package and
  reports `source: board`. The working directory travels with each request; the
  daemon's own warm-up delivers the package's script.
- `hand device setup` publishes the package and writes nothing locally. Its
  `--from` defaults to `.hand/plugin.json`.
- `hand device list` reports `configured` as "holds a valid package" and `dut`
  as the package's `model`, so a board is `configured` the moment it is
  published, from any checkout.
- Separate enumeration cache fill from script warm-up: every board with a control port
  has its package read/cached, even without a REPL; script delivery additionally needs REPL.
- Resolve download's document/target inside lending before lease grant. Validate the host
  image after the lend result but before hooks/programmer, releasing any acquired lease
  on image failure; this replaces the old pre-lease-request validation timing.
- A target's `channel` becomes optional: absence means no HAND UART is used, as for SWD.
  Download omits IPC `channels`; the daemon selects the target and reserves the board for
  one download, optionally borrowing its declared UART. Explicit nonempty IPC `channels`
  remains direct group lending; explicit empty/null is invalid. No new IPC method is added.
- A no-UART download needs no CH344 attribution or offline preflight and closes no UART.
  It still has one owned download lease across power hooks/programmer. Its eleven-member
  report carries `null` for `channel` and `port`; `{port}`/`{baud_rate}` without a declared
  UART are document errors, never fabricated values.
- **BREAKING** Remove the implicit `pre_download`/`post_download` script-name convention.
  Each target runs only the hooks it explicitly declares; an omitted hook is skipped even
  when the script defines the conventional function. Targets may explicitly share a hook.
  Lend returns the declared target facts without script scanning or effective-hook fields.
- `hand --skill` gains the resolution rule, the `.hand/` layout, explicit per-target hooks
  and the no-UART/SWD flow.

## Capabilities

### New Capabilities

_None._

### Modified Capabilities

- `device-management`: replace the identity configuration requirements with
  package-backed identity; `device setup` loses `--alias` and the local write;
  `device list` derives `dut`/`configured` from the package; selection is by
  `hw_id` or the only board; the daemon caches each board's package per session.
- `channel-management`: remove `channel set` and the DUT-file merge layer;
  `--dut` becomes `--device`; channel settings are built-in defaults then the
  document's entries; `channel ls` no longer reads a document; download leases reserve
  the board independently of optional UART borrowing, while direct groups keep their rules.
- `product-plugin`: `model` is interpreted as the key that pairs a local
  document with a board; `call`, `download`, the warm-up and `plugin info`
  follow the one resolution rule; a download without a local document needs an
  explicit `<IMAGE>`; targets may omit `channel` for SWD or another non-UART programmer,
  without losing download exclusivity or declared hook execution; implicit hook discovery
  is removed in favor of explicit per-target declarations.
- `skill-manual`: the manual documents `.hand/`, the resolution rule, the
  `--device` spelling and the removed commands.

## Impact

- `crates/daemon/src/identity.rs` (directory resolution, file loading) is
  removed; `crates/daemon/src/channel/config.rs` loses its file layer and
  keeps the document-to-settings merge; `plugin.rs`'s `local_script` becomes
  the resolution rule's local half.
- `crates/contracts/src/{device,channel}.rs`: `DeviceRunParams` and `ChannelLendParams`
  carry the requesting command's working directory.
- `crates/daemon/src/control.rs` (`Bench`, `select`, warm-up) and `server.rs`
  (`device.list`, `device.status`, `device.run`, `channel.lend`) select by
  `hw_id` and read the package cache.
- `crates/hand/src/{setup,cli,channel commands,skill.md}` and every test under
  `crates/hand/tests` and `crates/daemon/tests` that writes a DUT file or
  asserts an alias.
- Existing files under `%APPDATA%\hand\devices\` and `~/.config/hand/devices/`
  become orphans; no migration reads or removes them.
- `AGENTS.md`'s cross-platform rule is unaffected: the `.hand/` directory is a
  plain relative path on every host.
