# Design

## Context

See `proposal.md` - Why. Today a board is addressed through `Identity { alias, hw_id }`
loaded from `*.json` files in a per-user directory, and `Bench::select` resolves an alias
first and an `hw_id` second. `plugin::local_script(hw_id)` walks that directory to find the
file declaring the board and reads the `plugin` document it names; `product_dut` does the
same for `download`. The daemon already reads `/product/plugin.pkg` over the control
session (`device.read`, warm-up fallback) and already keeps a per-board session with a
delivered-script digest; it has no package cache. The package format is fixed: a header,
a type-1 manifest section holding the document bytes, a type-2 script section. The document
rules are `plugin::validate_manifest(document, text)` (no script on disk needed) and
`plugin::Plugin::load` (needs the script).

The control session (`crates/daemon/src/control.rs`) owns one serialized turn queue per
board; `Turn::Provision` completes `fs.put` + `fs.get` + compare as one turn, and
`warm_published` is enqueued on its answer. The CLI's `download` path reads configuration
itself (`crates/hand/src/download.rs` `select_dut`, `product_dut`) before contacting the
daemon; the daemon's `channel.lend` re-resolves the DUT the same way.

Constraints that shape the approach: specs are the source of truth and the `AGENTS.md`
cross-platform rule applies (`.hand/` is a plain relative path everywhere); no new IPC
method and no new error kind; `plugin check` stays offline; `device dump` and
`plugin info` must read the board's bytes, not a cache.

## Goals / Non-Goals

**Goals:**

- One resolution rule for the product document, shared by `call`, `download` and the
  channel settings a lease applies; the daemon's own warm-up always delivers the package.
- The daemon owns the rule and the cache; the CLI never reads a document for `call`,
  `download` or `channel lend` any more.
- The first control-port enumeration fills each board's package cache with one `fs.get`,
  whether or not a REPL port exists; document-dependent requests use RAM thereafter.
  Explicit `plugin info`/`device dump` reads and provisioning read-back remain exceptions.
- Deleting the identity directory, `channel set`, `--alias` and the `--dut` spelling
  without leaving dead modules behind.
- Preserving SWD downloads without inventing a UART dependency: target `channel` is
  optional; download ownership, execution of declared hooks and checked release are preserved.

**Non-Goals:**

- Changing the package format or the board firmware.
- Migrating or removing existing files under the identity directory.
- Caching anything across daemon restarts.
- Making `model` unique per board or per bench.

## Decisions

### D1. The resolution rule lives in the daemon, as one function

`daemon::plugin::resolve(cwd: &Path, published: &Published) -> Result<Resolved, DiscoveryError>`
has two successful outcomes, `Local(Plugin)` and `Board`, and refuses invalid local content
with an error. `Published { model: String }` comes from a valid cached manifest; callers
first reject an absent or invalid package, then obtain board manifest/script bytes from the
same cache when the result is `Board`. `call` and `channel.lend` use this rule with the
working directory the request carried; `download` receives its result through lending.
The warm-up does not call it (D4). The CLI's
`download::select_dut`/`product_dut` and `plugin::local_script` are removed.

*Why:* one rule in one process means no window between a client's read and the daemon's,
which is the same reason `call` already resolves its selector in the daemon. The working
directory is the requesting command's, because the command is what the user ran from a
directory, and a daemon serves commands from several.

*Alternative rejected:* keep the CLI reading `.hand/plugin.json` for `download` so the
"selection opens no port" invariant survives. It cannot: the rule needs the board's `model`
to decide, so the first read is unavoidable, and two readers would disagree about validation.

### D2. `.hand/plugin.json` is resolved against the requesting command's working directory

`DeviceRunParams` and `ChannelLendParams` gain `cwd: String`, which every CLI command fills
with `std::env::current_dir()`. The daemon joins `.hand/plugin.json` onto it and reads; it
does not canonicalize, does not require it to exist (a vanished directory is the same
absence as no document) and renders it through `readable()` in messages. `device.list`,
`device.status`, `device.provision` and `device.read` carry no `cwd`: they read no document.

*Why:* the user runs `hand` from a product's directory; two checkouts of two products on one
daemon each see their own `.hand/`, which is the whole point of replacing the per-user file.
The daemon's own directory is an accident of which command started it.

*Alternative rejected:* the daemon's start-up directory. It makes the first command's
directory silently authoritative for every later command, and two checkouts would disagree
about the same board depending on which one happened to start the daemon.

*Risk:* two requests from two directories resolve to two local documents for one board. The
session's delivered-script digest already handles that: a request whose resolved script
differs from the held digest delivers again (`injected: true`), so each request runs its own
document and the cost is one delivery on a switch. Recorded as the designed behaviour, not a
deferral.

*Validation:* `cwd` must be absolute; a relative one is `invalid-request` before any board
is touched. Windows verbatim spellings are accepted as they are; `join` handles the prefix.

### D3. The package cache is per control session, keyed by `hw_id`

`Control` holds a per-session package map beside its sessions, shared with workers behind
`Arc<Mutex<HashMap<String, CachedPackage>>>`, where `CachedPackage` is
`Valid { bytes: Arc<[u8]>, manifest: Manifest }` or
`Invalid { bytes: Arc<[u8]>, reason: String }`. `package(hw_id)` returns a cloned snapshot.
The sweep's enumeration is the trigger: for every enumerated control port,
`package_needs_fill` independently schedules one `fs.get` of `/product/plugin.pkg` and stores
its validation result. A REPL port is not required for this fill, and a session already
marked warmed does not suppress an outstanding fill. When a REPL port also exists, the
script warm-up is ordered after the fill on that board's serialized session (D4).
`Turn::Provision` stores the compared bytes before its answer and warm-up, without another
read. `Turn::Read` of the package path for `plugin info`/`device dump` always reads the board
and refreshes the entry on success. The fill and explicit read can share this answer path;
a `purpose: Fill` marker is not required when it adds no behavior. A board that leaves the
enumeration loses its entry with its session. A worker may finish already-started I/O after
that session is discarded; its cache update must be fenced to the originating live session,
so it cannot revive an absent board's entry or overwrite a replacement session's package.

*Why:* the sweep already runs every second and already opens the control session for a new
board; the read costs one turn on a session that is being opened anyway. A request on a cold
session therefore waits at most one sweep interval, and `device.run`/`channel.lend` enqueue
behind the cache-fill turn rather than performing their own `fs.get`.

*Alternative rejected:* lazy fill on first request. It makes the first `call` after a replug
pay the read inside its 5 s budget and adds a second path that can open a control port.

*Bad packages are cached as bad:* the old board in the bench session held a manifest without
`targets`; re-reading it on every request would cost a turn each second for nothing. The
`Invalid` entry is answered as `config-invalid` with the stored reason.

### D4. Enumeration fills the cache; the warm-up delivers the package only

The sweep (and status identification) checks cache fill for every control-port board before
checking REPL availability and `warm_needed`. A board without a REPL still has its package
cached but receives no script delivery. For a board with both ports, `warm` uses
`CallScript::Board` after the fill. The warm-up has no requesting command, so it has no
working directory and cannot apply the local rule: it delivers the cached package's script
section. A local-document refusal cannot arise here. A request that resolves a local document delivers that document's script when its
bytes differ from the held digest - the existing delivery rule - so the first `call` from
a directory with an edited script costs one delivery, and a `call` whose script matches the
warm-up reports `injected: false`.

*Why:* this keeps the existing "a warm-up is best effort and not retried" contract without
inventing a directory for the daemon to guess. The alternative - remembering the last
request's `cwd` and warming with it - delivers the wrong script whenever two directories
alternate, costing a soft reset each time; the digest rule makes the correct behaviour fall
out for free.

### D5. `download` asks the daemon for the resolved document half

`download` keeps its local steps in order: screen args → `channel.lend` carrying the
selector, the target name and absolute `cwd`, with IPC `channels` OMITTED → the daemon
resolves the document/target by D1 and reserves that board for the download. The result
adds `document: LendDocument { source, target, download, image_base: Option<String>,
channels: Vec<ChannelEntryFile> }`. `download` carries the existing validated download
block; `target` names the daemon-selected member. These are serializable contract facts,
not a second loader. Existing `Download`/target types may live in contracts and be
re-exported by the daemon; no dependency cycle or new Cargo dependency is needed.

Each target executes only its explicitly declared `pre_download`/`post_download` names.
An omitted hook is skipped even if the selected script defines `pre_download()` or
`post_download()`. No hook is inferred from script text, the download block or another
target. Targets may explicitly share the same function. The declared names already
carried in `LendDocument.download` are the complete hook facts: neither a script carrier,
an effective-hook member nor an extra read/IPC is added. This removes the implicit naming
convention rather than retaining an old-design compatibility branch.

IPC `channels` becomes `Option<Vec<String>>`: omitted is automatic download mode;
an explicitly supplied nonempty array is direct group mode. Explicit `[]` or `null`
remains `invalid-request`; absence is not defaulted to an empty group. The mode is not
inferred from `holder` or a magic channel spelling. Both modes use D1 and return the
resolved document. A selector, package, document or target failure precedes any handle
closure or published lease. A cold request waits for the enumeration's fill, never reads
the package itself. No separate enumeration/resolve IPC request is added.

A target's document `channel` is optional. When present, it resolves through that
resolved document's aliases/settings and automatic download mode borrows the resulting
single UART after offline/conflict preflight. When absent, the programmer uses its own
interface (for example CMSIS-DAP/SWD): no CH344 binding is required or inspected for this
lend, no UART closes, and result `channels` is empty. Either automatic mode retains one
owned, board-level download lease keyed by `hw_id`, so another automatic download on the
same board fails as `channel-lent` even if it names another target or UART. Distinct boards
are independent. Direct groups retain per-channel conflict/offline rules; a no-UART
download does not freeze unrelated UART capture. The ordinary connection/token ownership,
idempotent release, stale-token fencing, disconnect/abort cleanup and no cross-restart
lease guarantees apply to board-only leases too. Validation/acquisition failure must not
leave a board reservation behind.

The CLI resolves and validates the host image after receiving the lend result, because only
then does it know the selected document and its image base. A board-source document needs
explicit `<IMAGE>`. Missing, non-regular or unreadable images fail before any download hook
or programmer starts; every such failure releases an acquired lease. This intentionally
replaces the old 'before any lease request' timing, not the no-programming-on-error rule.
Argument-only screening still precedes the request, and successful downloads keep one lease
across hooks and programmer.

*Why:* `channel.lend` already owns the request's lease lifetime. Resolving the document
there avoids a second round trip; separating download ownership from optional UART
borrowing also lets SWD use that lifetime without borrowing a fictitious serial channel.
Declared power hooks use the HAND REPL, not the target UART, and keep their existing
execution and failure order. Explicit declarations avoid the cross-target behavior coupling
of a shared script's conventional function names. `{port}` and `{baud_rate}` require a declared target channel; a no-UART
target using either fails document validation before lease grant or programming. `{image}`
and `{tool_dir}` keep their existing rules.

*Alternative rejected:* a new `device.resolve` method. It adds an IPC method, which the
download requirement forbids, and a second request.

*Trade-off:* `ChannelLendResult` grows, and `channel.lend` is the only method that returns
document content. The `device.run` answer already carries `source`/`document`/`script`, so
the precedent is set. `download` retains the eleven report names/order. `channel` and
`port` are strings for a UART download and `null` for no-UART; text uses `-` for the two
absent values as it already does for skipped hooks. No baud rate or port is fabricated.

### D6. `device.list` reports the cache

`Bench.identities` is replaced by `Bench.boards: Vec<Board { hw_id, control_port, repl_port,
model: Option<String> }>`, where `model` is `Some(model)` when the cache holds a
`Valid` entry for that board, else `None`. Status also reports only enumerated boards;
there is no reported 'no control port' ghost entry. `reconcile` becomes: each enumerated board is one
entry, `dut = model` or `hw_id`, `configured = model.is_some()`. There is no "configured but
offline" row any more, because nothing on the host declares a board that is not attached.

*Why:* this is what makes `configured` mean "the board publishes a package", from any
directory, and it drops the identity loader entirely.

*Trade-off:* a board that publishes a package but is unplugged no longer appears in
`device list`. It could not be called or downloaded to anyway; the previous row was a
statement about a file.

### D7. Selection by `hw_id` only, `--device` everywhere

`Bench::select` drops the alias branch; a 16-hex spelling that matches an enumerated board
selects it, anything else is `channel-not-found` with the hw_id hint. `cli.rs` renames
`--dut` to `--device` on `channel ls/read/send/attach` and `device status`; `channel set`
and `device setup --alias` are removed from the parser.

Both automatic download lends and direct group lends select only from the current
control-port enumeration. No retained channel binding, old lifecycle, cached model or
host file supplies a fallback when a board is absent. An explicit absent `hw_id` is
`channel-not-found`; no enumerated board without a selector is the same refusal. This
is the current design, not a compatibility layer for the removed selection rules.

Existing leases remain owned after disappearance/replacement, with frozen UART rings,
checked release, disconnect/abort cleanup and safe recovery. A replacement board does
not inherit them; its fresh UART lifecycle starts only after the old lifecycle's final
lease/reservation has ended. Retention exists for safe cleanup, not to permit new lends
to the absent old identity. Direct groups may still lend an offline UART when its board
is currently enumerated and the other document/attribution/conflict rules are satisfied.

*Why:* one spelling and one enumerated selection rule; the alias no longer exists.

### D8. The channel merge is two-level

`config::build(file, identity, file_entries, plugin)` becomes
`config::settings(manifest: Option<&Manifest>) -> DutChannels`: the cached package's entries
over the defaults. The manager binds a board's channels from the cache alone, because binding
is the daemon's own action; an `Invalid` or absent package binds with defaults so `channel
ls/read/attach/send` keep working. Ordinary channel commands resolve aliases against these
cached bindings and never consult a local document. A `channel.lend` instead resolves its
channel aliases and effective baud rate against the request-resolved document; a different
local alias affects only that lease, not the ordinary commands' cached aliases. Resolution
failures are reported to `call`, `download` and `lend` only.

*Why:* the "invalid configuration never blocks a channel command" contract survives with a
different cause (a bad package instead of a bad file), and the bind path never has to guess
a working directory.

### D9. `device setup` without `--alias`, `--from` defaulting to `.hand/plugin.json`

`prepare(directory, from, alias, device)` loses `directory` and `alias`; `install()` is
deleted; `DeviceSetup` and the `file` answer member are removed. The answer keeps `dut`
(now `model`), `hw_id`, `path`, `size`.

### D10. Package cache and `device.read` of the package path

`plugin info` and `device dump` must report the board's current bytes, so `device.read` of
`/product/plugin.pkg` does not consult the cache. On success it refreshes the cache entry
(free: the bytes are already in hand); on a board error it leaves the cache alone, because
`path-unknown` during a re-publish is transient.

### D11. Test strategy

The daemon's stand-in (`crates/daemon/tests/common`) answers `fs.get` of the package path
from a per-test byte buffer, so a test publishes by writing that buffer and "replugs" by
changing the enumerated `hw_id`. Every `crates/hand/tests/*` fixture that writes a DUT file
is rewritten to write `.hand/plugin.json` under the command's working directory and set the
stand-in's package bytes. A dedicated case runs two commands from two scratch directories
with matching models and different scripts against one daemon and asserts each reports its
own `source: local` path and the second reports `injected: true`. `skill_manual.rs` asserts
the new phrases. Download tests distinguish omitted IPC channels from explicit empty/null,
validate optional target channels, prove no-UART acquisition with no CH344 and no UART
closures, and exercise competing downloads plus explicit/disconnect/abort release. CLI
cases retain the UART assertions and add SWD hooks, nullable port/channel output and
checked image-failure release for board-only leases. Replace the implicit-convention
expectations with omitted-hook skips despite top-level conventional definitions, for local
and board sources; cover target-specific explicit hooks and intentional shared hooks.

## Risks / Trade-offs

- [Two directories resolve to two local documents for one board] → designed: the session's
  delivered-script digest makes each request run its own document, at the cost of one
  delivery when the directory switches; the answer's `document` path says which one ran.
- [A cold daemon's first `call` waits for the sweep's `fs.get`] → bounded by one sweep
  interval plus the link's per-exchange budget; the call's 5 s budget starts at its first
  byte, which is after the cache is filled because the turn is enqueued behind it.
- [`ChannelLendResult` grows] → documented in the contracts crate with the same `source`
  vocabulary as `device.run`; no new method.
- [Orphan files under `%APPDATA%`] → not read; the manual says so once.
- [Two boards with the same `model`] → both list under that `dut`; selection needs `hw_id`;
  `--device <model>` is `channel-not-found`, by design.
