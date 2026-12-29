# Design

## Context

See proposal.md - Why. The relevant current state:

- `crates/hand/src/plugin_info.rs` already does the read half: `device_endpoint()`
  (lazy start), one `device.read` for `/product/plugin.pkg`, base64 decode,
  `plugin_package::inspect`. `inspect` returns a `Layout` with each section's
  `offset`/`length` and no payload bytes; the daemon's `package_script` and the
  package tests slice a section out of the package by those two numbers.
- `device.read` takes `{hw_id, path}` (`DeviceReadParams`, `ipc-protocol`). The
  daemon's `device_read` looks the hardware ID up in the bench's `ports` and
  answers `channel-not-found` with `READ_HW_ID_HINT`; `read_failure` already maps
  the board's `path-unknown` to `config-invalid` with the
  `hand device setup --from <FILE> --device <hw_id>` hint.
- `Bench::select` (`control.rs`) is the selector rule `hand call` states: alias
  first, `hw_id` second, the only control port when absent,
  `channel-not-found` / `channel-attribution-ambiguous` otherwise. Only
  `device_run` calls it.
- `Plugin::load_document` (`plugin.rs`) interleaves pure document rules with disk
  reads: strict parse → one object → shape → `version`/`model` → `script` not
  absolute → script path → **read script** → **sibling import scan** → channel
  entries → `download` block. `hand call`'s fallback ("only an absence falls
  back to the board copy") depends on a missing script being reported before a
  channel or `download` fault.
- `plugin_check.rs` has a private `absolute()` (cwd join, no lexical rewrite) and
  a `normalize()` used for its `script.outside` report.
- Tests: `plugin_info.rs` and `device_setup.rs` drive a stand-in daemon on both
  hosts through `tests/common`; `skill_manual.rs` (Unix) pins the lazy-start set
  literally; `serve_control.rs` has the `device.read` end-to-end cases;
  `plugin_package.rs` and `plugin.rs` unit-test every format and document rule.

## Goals / Non-Goals

**Goals:**

- One command module whose every decision before the first write is pure and
  unit-testable without a process.
- No second copy of any rule: format rules through `inspect`, document rules
  through the loader's own code, selection through `Bench::select`.
- The loader's observable behaviour and check order unchanged for every existing
  caller (`device setup`, `hand call`, `hand download`, `plugin check`).
- A test budget that proves each new behaviour once, at the cheapest layer that
  can observe it, and re-tests no rule where it already lives.

**Non-Goals:**

- Alias selection for `plugin info --device` (its parser and spec stay 16-hex).
- Exporting a package whose `script` leaves the document directory (refused).
- Repairing or diffing an existing tree; the command replaces with `--force` or
  refuses - it never merges.
- Any board-side change, any REPL delivery, any identity-configuration write.

## Decisions

**D1 - `dump.rs` holds a pure half and an I/O half.**
`unpack(bytes, dir) -> Result<Unpacked, DiscoveryError>` runs `inspect`, slices
the manifest and script sections, validates the manifest text, checks the script
bytes and resolves the contained script path; it touches no file.
`contained(dir, declared) -> Result<PathBuf, DiscoveryError>` is the path rule
alone. `run(to, device, force, json)` does the I/O in D2's order and renders.
Unit tests cover `contained`'s table and the UTF-8 rule in-process; the
integration suite covers wiring, ordering, output and overwrite behaviour.
Rejected: one monolithic `run` - every rule would need a stand-in daemon and a
package to be exercised.

**D2 - The order is fixed and nothing touches the disk before step 5.**
(0) An empty `--to` is refused by the argument parser, so it can never mean the
working directory: the PRD's pre-check clause asks for argument legality, and the
mirror command has no such spelling either (`image_arg` refuses an empty or blank
value). (1) `--to` exists and is not a directory → `config-invalid`, no endpoint
resolved. (2) `device_endpoint()` then `device.read`. (3) `unpack`. (4) The
overwrite check: without `--force`, `<DIR>/plugin.json` or the script target
existing → `config-invalid` naming the file, hint naming `--force`. (5)
`create_dir_all(script.parent())` - which creates `<DIR>` when the script is at
its root - then `fs::write(script)`. (6) `fs::write(<DIR>/plugin.json)`.
(7) Render. A failure at any step leaves no directory before (5), and at most a
complete script file without its manifest after it. The manifest is written last
for the same reason `device setup` writes the binding last: it is the file whose
presence means "done", and `hand plugin check` on a directory without it fails
loudly rather than validating a half export.
Rejected: temp-file-and-rename for each file - two renames are not one
transaction, a crash between them still leaves a half export, and a killed run
would leave a third file the overwrite rule then has to classify.

**D3 - The daemon resolves the selector, inside `device.read`.**
`DeviceReadParams` becomes `{ device: Option<String>, path: String }` with
`deny_unknown_fields`, `device` omitted when absent; `device_read` takes
`Option<&str>`, calls `bench.select(selector)?` on the bench read it already
performs, and reads on `selected.hw_id`/`selected.port`. `READ_HW_ID_HINT`
retires: `Bench::select`'s hint names `--device <alias or hw_id>`, which is true
for the method, and the `product-plugin` requirement pins `plugin info`'s failure
*kind*, not its hint. `plugin_info.rs` sends `device: Some(hw_id)` and keeps
`hardware_id_arg`.

One consequence is recorded rather than hidden: `device.read` now resolves
alias-first for every caller, `plugin info` included, so a DUT file whose alias is
spelled as 16 hex digits outranks another board's `hw_id` for
`hand plugin info --device <HW_ID>` as well as for `hand call`. That is the rule
this method states and the identity loader's own precedence; the command's
failure *kinds* are unchanged, and `plugin info`'s parser still accepts only the
16-hex spelling it always did.
Rejected: a CLI lookup through `device.list` before the read - a second USB
enumeration, a second copy of the alias-first rule, and a window between the two
requests in which the bench can change; the `select-call-board-by-alias-or-default`
design rejected the same alternative for the same reasons (its D1).
Protocol version stays 1, by that change's D6 argument: the method name, the
answer members and the error payload are unchanged, and both skew directions
refuse rather than misfire - an old daemon lacks `hw_id` and answers
`invalid-request`, a new daemon refuses the stale `{hw_id, path}` spelling before
any turn is served.

**D4 - The document rules are factored, not copied, and the loader's order is kept.**
`load_document` is split into `parse_document(document, text) -> ParsedDocument`
(strict tree, one object, shape, `version`/`model`, `script` not absolute, the
joined script path) and `check_rest(document, directory, &ParsedDocument)`
(channel entries, then the `download` block). `load_document` calls them in its
present order: parse → read script → sibling import → `check_rest`, so every
existing test and every caller's failure precedence is unchanged. The new public
`validate_manifest(document, text) -> Manifest` is `parse_document` followed by
`check_rest`; `Manifest` carries `version`, `model`, the declared `script`, the
channel entries and the `download` block.
The dump passes `<DIR>/plugin.json` as `document`: every message then names the
file the bytes would become, and `download.image` resolves against `<DIR>`,
exactly as it will once exported. The dump wraps it as
`cannot dump /product/plugin.pkg from board <hw_id>: <rule>`, the shape
`plugin info` uses for `inspect`'s refusals.
Not applied, because no host file exists yet: the script's existence (trivially
true - the bytes are in hand) and the sibling-import scan (there is no script
directory until the export lands). Consequence under Risks.
Rejected: moving channels/`download` ahead of the script read in the loader to
make one function - it changes which fault `hand call` reports for a document
with both a missing script and a broken block, and `load_if_script_present`'s
"three absences" rule depends on the current precedence.

**D5 - The script section is judged as the loader judges a script file.**
`std::str::from_utf8` on the section bytes; a failure is `config-invalid` naming
the package. This mirrors `read_script`'s `read_to_string` and the
`product-plugin` rule "whose bytes are UTF-8 text"; nothing is parsed or run.

**D6 - The path rule is component-based, not lexical-containment.**
`contained` accepts a `script` whose components are all `Normal` and at least one
long, joins it to `<DIR>`, and refuses the result when its final component is
`plugin.json` under ASCII case folding. `Prefix`, `RootDir`, `ParentDir` and
`CurDir` are each refused with a message naming the declared `script`.
Rejected: resolving `..` lexically and checking containment (the `plugin check`
approach) - it admits `a/../b.py`, one more shape to reason about for no real
document, and `plugin check` already reports such scripts as `outside`. The
case-folded manifest check exists because a manifest declaring `plugin.json` or
`PLUGIN.JSON` as its script would otherwise write the script over its own
manifest on a case-insensitive host.

**D7 - Overwrite is consent, and a failed write is `config-invalid`.**
The existence check names the file that exists and hints at `--force`; it runs
after `unpack` because the script target is unknown until the manifest is read.
A write or `create_dir_all` failure is `config-invalid` naming the path and the
OS error - the kind `device setup` uses for its local write - with no hint: the
next step depends on the error.

**D8 - Paths are reported absolute and never canonicalized.**
`plugin_check::absolute` becomes `pub(crate)` and is reused: a relative `--to`
is joined to the working directory, with no lexical rewrite, because
canonicalization would resolve symlinks differently from the shell that will
consume the report. `directory`, `document` and `script` are reported that way;
`size` is the package's byte length, which `inspect` has already checked against
`total_len`.

**D9 - Documentation moves with the command.**
`skill.md` gains a `device dump` paragraph in the Device section and
`device dump` in the lazy-start set (which `skill_manual.rs` pins);
`cli.rs`'s `after_help` names `dump`; `README.md` gains one capability bullet;
`doc/design.md` §3 gains one paragraph beside `plugin info`'s. `windows_skill.rs`
needs no change: it pins the command *groups* and the contract phrases.

**D10 - Required hosts and how Linux is reached.**
Windows natively on the development host; Linux natively on `legend` through
`hc`: `git archive 085cf6e` extracted to `~/hand-verify/add-device-dump`, the
working tree's `git diff HEAD` plus new files applied with `git apply`, an
own `CARGO_TARGET_DIR`, `TMPDIR=/tmp`. The four Cargo commands run on both;
macOS execution is supplementary and is reported not verified. Each round's
report records the patch's file list so a missing file shows as a mismatch with
the Windows run, not as a pass.

**D11 - The test budget.** Each new behaviour is proved once, at the layer that
can observe it. Nothing below re-tests a rule where it already lives.

| Layer | Change | New test functions |
|---|---|---|
| `contracts/src/device.rs` | `device_read_shapes_are_exact` becomes `{device?, path}`: absent member omitted, present member, `{hw_id, path}` refused | 0 (modified) |
| `daemon/src/plugin.rs` | `validate_manifest` accepts a manifest whose script is not on disk (proves the split; the existing loader tests prove the order) | 1 |
| `daemon/tests/serve_control.rs` | existing read cases send `device`; an absent selector reads the only board; `{hw_id, path}` is `invalid-request` with no turn served | 2 |
| `hand/src/dump.rs` | `contained` table: `../x.py`, `/x.py`, Windows `C:x.py`, `.`, `a/../x.py`, `plugin.json`, `PLUGIN.JSON`, empty → refused; `x.py`, `bin/x.py` → accepted at the expected target. Non-UTF-8 script section → `config-invalid` | 2 |
| `hand/tests/device_dump.rs` (round 4) | the two spec-stated behaviours the first budget missed: a nested `script` creates its directory and is written there; a manifest that cannot be written after the script lands is `config-invalid` naming that path, leaves the complete script and no extra file | 2 |
| `hand/src/output.rs` | `device_dump` in both modes: exact object, member order, text lines | 1 |
| `hand/tests/device_dump.rs` | (1) canonical package → two byte-identical files, exactly one `device.read` carrying `{path}` alone, the six-member object, `plugin check` on the export exits `0` with `total_bytes == size`, and `build(Plugin::load(<DIR>)) == board bytes`; (2) `--device front-lock` forwarded verbatim and the answer's `hw_id` reported; (3) `--to` regular file → `config-invalid`, no request; (4) existing manifest refused without `--force` with bytes unchanged and no script, replaced with `--force`; (5) `../shared/actions.py` → `config-invalid`, `<DIR>` not created; (6) repeated `model` → `config-invalid`, nothing written; (7) forwarded `path-unknown` → `config-invalid` with the setup hint, stdout empty, `<DIR>` not created; plus the round-4 pair below | 9 |
| `hand/tests/plugin_info.rs` | request body asserts `{"device", "path"}` | 0 (modified) |
| `hand/tests/skill_manual.rs` | `LAZY_START` gains `device dump` | 0 (modified) |
| `hand/tests/cli_shape.rs` | the pinned `device` set gains `dump`; the malformed-invocation list gains `device dump` without `--to` and with an empty `--to` | 0 (modified) |

Fifteen new test functions. Deliberately **not** exercised again through the
dump, with where each is already proved:

- every `inspect` format rule - `plugin_package::tests`, including the
  fifteen-case rejection table; the dump calls the same function, and its
  "nothing written" half is proved by (5), (6) and (7);
- every document rule - `plugin.rs`'s loader tests, which run through the same
  `parse_document` and `check_rest`; (6) proves the dump is wired to them;
- every `Bench::select` branch - `control.rs`'s selection tests; the two
  `serve_control` cases prove the wiring and the stale-spelling refusal;
- `channel-offline`, `channel-not-found` and `channel-attribution-ambiguous`
  forwarding - `serve_control.rs`'s read cases and `plugin_info.rs`'s forwarded
  failure cases use the same `device_call` path;
- text mode at process level - the `output.rs` unit test renders both modes;
- `windows_skill.rs` - no content it pins changes.

## Risks / Trade-offs

- **Wire skew on `device.read`.** A CLI and daemon from different builds answer
  `invalid-request` to each other → both directions refuse, never misread a
  board; `hand daemon stop` followed by any command restarts the matching
  daemon, which `device_call`'s `unknown-method` hint already says.
- **The sibling-import rule is not applied.** A script whose import a file
  already in `<DIR>` provides exports fine, and `plugin check` on the export
  then refuses it → documented in the design and the requirement's scope; the
  fault is in the operator's directory, not in the package, and the check
  reports it by name.
- **Symlinks under `<DIR>`.** `fs::write` follows a symlink at the script
  target; without `--force` the existence check refuses it, with `--force` the
  operator asked for that path → accepted; the directory is the operator's own.
- **Case-insensitive hosts.** `PLUGIN.JSON` as a script would overwrite the
  manifest → refused by D6's case-folded check.
- **A failure between the two writes** leaves a complete script and no manifest
  → the state D2 chose as the loudest; `--force` re-runs it, and `plugin check`
  fails on the directory until then. The ordering and that state are proved by the
  round-4 case, not only by reading the code.
- **Linux runs on a patched copy.** A file missing from the patch would not be
  tested there → the round report lists the patch's files and the test counts
  are compared with the Windows run (D10).
