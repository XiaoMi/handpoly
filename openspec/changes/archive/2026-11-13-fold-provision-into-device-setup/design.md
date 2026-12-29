# Design: one `device setup` that installs and publishes

## Rulings this design records

The human ruled all seven alignment questions; each is a constraint here, not an option.

| Question | Ruling |
|---|---|
| Merged output | Flat `dut`, `hw_id`, `file`, `path`, `size`; `path` is always `/product/plugin.pkg`, `size` the confirmed byte count |
| Local write fails after the board confirmed | `config-invalid` naming the target file, hinting that the package is already published and a re-run writes the binding; the board is never rolled back |
| Publish is unconditional | A board that already holds identical bytes is published to and read back again; no comparison against a pre-read |
| Document content | Template members plus `hw_id` only; no package size, path or timestamp is recorded locally |
| Re-run | Same template and hardware ID re-publish, re-confirm and rewrite the same bytes, exit `0`, no "unchanged" shortcut |
| `device.provision` IPC name | Kept, with its payload; the wire and `hand-fw` are untouched |
| `plugin run` fallback hint | Names `hand device setup` as the publishing command |

## The pipeline

One function owns the order, so no caller can publish before the host half is decided or write the
binding before the board confirms.

1. **Hardware ID** - the argument parser rejects anything but 16 uppercase hex digits, before a file
   is read (unchanged: `hardware_id_arg`).
2. **Template** - `resolve_template` parses the template, refuses an `hw_id` member and an empty or
   whitespace-bearing `alias`, and resolves `plugin` against the template.
3. **Product plugin** - the plugin document is read under the loader's rules; a missing, malformed or
   rule-breaking document is fatal here, unlike at configuration load time.
4. **Package** - `plugin_package::build` renders the canonical bytes; a script that is missing, too
   large or not a readable regular UTF-8 file fails here. A script outside the document's directory is
   legal and merely reported as a fact, here and by `plugin check`.
5. **Alias conflict** - `precheck` refuses an alias another hardware ID legally claims, naming both
   files.
6. **Rendered document** - the document to be installed is rendered and validated against the
   loader's rules, so a fault surfaced by rendering is a template fault named as the template.
7. **Publish** - one `device.provision` request carrying the hardware ID, `/product/plugin.pkg` and
   the package bytes; the daemon does `fs.put`, `fs.get` and the byte comparison inside one turn of
   that board's session and answers only when the bytes agree.
8. **Host write** - `write_atomically` creates the temporary file beside the target and renames it
   into place.

Steps 1-6 are the host precheck and produce **no side effect**: no `create_dir_all`, no daemon
request, no publish, and the configuration directory keeps exactly the files it had. Step 7 alone
touches the board. Step 8 alone touches host configuration, and only after step 7 answered with
matching bytes.

## Why this order

The board is the half that cannot be rolled back cheaply: `fs.put` publishes on completion, so a
write that has started either finishes or leaves the previous file, and there is no transaction to
abort. The host file is the half that can be replaced atomically. Making the last, atomic step the
one that records the new state means a failure anywhere earlier leaves both halves on the previous
package and the previous binding, which is a bench a person can retry rather than a bench they must
diagnose.

The reverse order would create the only state this change cannot repair: a binding that names a
plugin the board is not running. That state is exactly what today's two-command workflow produces
when someone runs `device setup` and forgets `device provision`.

## The one asymmetry

Step 8 can still fail after step 7 succeeded - a read-only configuration directory, a full disk, a
rename the filesystem refuses. The board then publishes the new package while the local file still
names the old plugin, and nothing can un-publish the board. This is reported as `config-invalid`
naming the target path, with the hint that the package is already published and that re-running the
same command writes the binding; the failure is never silent and never claims the board is
unchanged. It is the same recovery the two-command workflow needed, in the one case where the order
cannot help.

## Output

Both modes carry the same five facts, in this order:

```
  dut: brd
  hw_id: DD8FF4B190955835
  file: /home/eu/.config/hand/devices/DD8FF4B190955835.json
  path: /product/plugin.pkg
  size: 239
```

`--json` prints one object `{"dut":…,"hw_id":…,"file":…,"path":…,"size":…}` with `size` an integer.
`dut` and `hw_id` are the template's alias and the requested hardware ID; `file` is the written
path; `path` and `size` come from the daemon's answer, so they describe the bytes the board read
back rather than the bytes the host built. Rendering happens only after step 8, so a failure
never prints a partial object.

## Failures

| Fault | Kind | Message names | Side effects |
|---|---|---|---|
| Malformed `--device` | argument error | the flag | none |
| Template unreadable, unparsable, `hw_id` member, bad alias | `config-invalid` | the template | none |
| Plugin missing, malformed, rule-breaking | `config-invalid` | the plugin document | none |
| Script missing, too large, not a readable regular UTF-8 file | `config-invalid` | the script or document | none |
| Alias claimed by another hardware ID | `config-invalid` | both files | none |
| Rendered document invalid | `config-invalid` | the template | none |
| No control port for that board | `device-provision-failed` | the hardware ID | configuration unchanged |
| Board refuses the put or answers an error | `device-provision-failed` | the board's message | configuration unchanged |
| Read-back differs | `device-provision-failed` | `/product/plugin.pkg` | configuration unchanged |
| Daemon absent and unstartable | `daemon-start-timeout`, `ipc-unavailable` | the endpoint | configuration unchanged |
| Older daemon answers `unknown-method` | `ipc-unavailable` | the method | configuration unchanged |
| Configuration write fails after a confirmed publish | `config-invalid` | the target path, hinting a re-run | board publishes the new package |

No kind is added. Every row reuses one of the sixteen kinds a caller already switches on, and the
board-facing rows keep the payload the daemon produced so the message is the board's own.

## Hints

Every hint that told a person how to publish now names the merged command, spelled with the file
first and the hardware ID interpolated:

```
run `hand device setup --from <FILE> --device DD8FF4B190955835` to publish it
```

Three daemon-side sites (`server.rs:1434`, `:1547`, `:1553`) and two spec-level ones (the
`plugin info` absence and `plugin run`'s nothing-published fallback) change together, so no hint
names a command the CLI no longer has.

## Code shape

Two halves, split where the side effect is.

`hand_daemon::channel::config` today exposes one `install` that decides every host-side rule and then
writes, and its `precheck`, `render`, `validate_document` and `write_atomically` are private
(`config.rs:903,912,1133,1188`). Publishing has to sit between the rules and the write, so `install`
becomes a two-phase entry point in that same module:

- `prepare(directory, template, hw_id) -> Result<Prepared, DiscoveryError>` runs steps 1-6 in the
  order above - hardware ID, template, plugin, package build, alias precheck, rendered document and
  its validation - and answers the built package bytes, the rendered bytes, the target path, the
  alias and the hardware ID. It creates no directory and writes no file.
- `Prepared::package()` gives the CLI the bytes to publish; the build already happened, in its place
  in the precheck, so no caller can publish a package the host rules did not all pass on.
- `Prepared::install(self) -> Result<DeviceSetup, DiscoveryError>` creates the configuration
  directory and writes the rendered document atomically. It is the only half that touches host
  configuration, and a caller cannot reach it without a `Prepared`.

That keeps the order enforceable by the type system rather than by a comment, replaces `install` with
no change to any rule it already applied, and widens the daemon crate's surface by one function and
one struct with two methods instead of four loose functions. `crates/daemon/src/channel/config.rs` is
therefore in scope for this change for structure, visibility and the package build `prepare` now
performs - a build that can refuse a document `install` alone would have accepted, because the
builder applies the package format rules. Nothing in it learns about boards or the daemon request,
and both callers (`crates/daemon/src/channel/manager.rs:3111` and `crates/hand/src/cli.rs:891`) keep
working through the new names.

`crates/hand/src/provision.rs` becomes `crates/hand/src/setup.rs`, the one pipeline: `prepare`, then
one `device.provision` request carrying `Prepared::package()`, then `Prepared::install`, then render.
Its result type grows `file` and keeps `path` and `size`. `cli.rs` loses the `Provision` subcommand
and dispatches `Setup` there; `output.rs` has one renderer instead of two; `DeviceSetup` keeps its
meaning for the configuration layer, which must not learn about boards.

The contracts crate, the daemon's request handling and the board protocol are untouched.

## Tests

- `device_setup.rs` grows the ordering cases: a broken plugin, a conflicting alias and a rendered-
  document fault each run with a fake daemon endpoint that records requests and assert **no**
  request arrived, the directory was not created and the file is absent; a board failure (no port,
  refused put, mismatched read-back) leaves the target absent or old; a confirmed publish writes the
  file and reports five members; a second run is byte-identical.
- One new case for the asymmetry: a fake daemon that answers a confirmed publish while the
  configuration directory is read-only, asserting `config-invalid` naming the target, the hint about
  re-running, no file, and that the command did not print the success object.
- `device_provision.rs` disappears as a CLI surface and every one of its seven cases moves into
  `device_setup.rs`, renamed for the merged command: no port reports the board and the published
  path; a malformed hardware ID is an argument error; a broken template is `config-invalid` before a
  daemon; an enumeration failure keeps `device-discovery-failed`; a successful run reports the
  daemon's answer and writes the configuration; an older daemon is reported with the method name; a
  slow daemon gets no client deadline. The deletion is only defensible with that coverage carried
  over, which is why the task that deletes it is also the task that re-homes all seven.
- `cli_shape.rs` pins `device setup --help` (describes publishing, does not claim offline operation)
  and asserts `device provision --help` fails.
- `output_modes.rs` pins the five-member object and the five-line text form.
- `serve_control.rs`, `plugin_info.rs` and `plugin_run.rs` pin the new hint text.
