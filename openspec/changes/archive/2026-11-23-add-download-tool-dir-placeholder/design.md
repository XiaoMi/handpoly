# Design

## Context

See `proposal.md` for motivation and `specs/product-plugin/spec.md` for the contract.

- `crates/daemon/src/plugin.rs` validates every target's command with `check_download_command` and `check_download_placeholders`. All elements currently share the three-name whitelist. Loader consumers include plugin check, setup, local script callers and channel configuration; none may acquire an installed-tool dependency.
- `crates/hand/src/download.rs::run` currently renders all argv after acquiring a lease, then `run_sequence` calls the pre-hook and `run_child` resolves the first rendered element. The outer release owns first-failure precedence and must remain the only explicit release site.
- `crates/hand/src/tools.rs` returns a private `ResolvedExecutable` containing a `PathBuf` and source-specific startup advice. Explicit paths are unchanged; bundled candidates are built below a canonicalized Hand installation; PATH candidates are absolute. The selected candidate itself is not additionally canonicalized. `Source` need not become public.
- `render_element` scans only the template, so inserted braces are already non-recursive. `render_argv` currently returns strings and displays the image path lossily; extending that path to tool directories would lose native path units.
- `crates/hand/tests/download_tools.rs` already has a copied-install `Harness`, controlled child PATH/CWD, real native fixtures, report checks and checked cleanup. Its existing JSON observations suffice for ordinary argv boundaries; native encoding can be checked directly with `OsString` in renderer unit tests.
- `cover-download-on-windows` is separate work on the legacy download suite. This change does not depend on its completion or expand its boundaries.

## Goals / Non-Goals

**Goals:**

- Make selection a single owned result shared by directory rendering and spawning, while keeping the lease and hook failure structure intact.
- Separate first-element rendering from native argument rendering without changing the meanings or encodings of existing substitutions.
- Test literal argv delivery and actual resource use independently, on native Windows, Linux and macOS.

**Non-Goals:**

- No interpreter for path expressions, template suffixes, options, shell syntax or environment variables; no portable-path normalization layer.
- No new resolver algorithm, metadata precheck, cwd/PATH mutation, cache, dependency or production test-override variable.
- No generalized renderer framework or compiled template AST. The existing template scanner is sufficient.
- No image-path/report encoding cleanup, legacy suite conversion, installer work or HPKG-resource capability. Automatic cross-platform path joining is explicitly outside this change, not a silently missing Windows implementation.

## Decisions

### D1. Preserve a literal placeholder model

`{tool_dir}` inserts a native directory value into otherwise literal text. Use `Path::join` to construct resolver candidates as before, never to interpret the remainder of an argument template. This keeps `--config={tool_dir}/x.yaml`, repeated placeholders, `..`, spaces and metacharacters ordinary argv text, with no new parsing precedence.

The template's separators remain exactly as authored. On Windows, a native directory containing backslashes plus a `/targets/x.yaml` suffix produces mixed separators. A `\\?\` prefix is also preserved. `C:probe-rs.exe` has parent `C:`, so a literal slash suffix can turn the resulting resource spelling into a drive-root-relative spelling; Hand does not repair it. These are specified outcomes, not implicit native joins.

Alternative: consuming a suffix with `Path::join` would require defining where a path ends within an option, repeated placeholder or mixed template; rooted suffixes can replace the base. Restricting new syntax to a path-expression form would be a different proposal. Rewriting separators or dropping verbatim prefixes would violate the approved literal/source-path contracts.

Portability here means that a document needs no machine-specific directory string and the placeholder has the same relationship and substitution rule everywhere. It does not guarantee identical tool selection/version, resource layouts, or universal acceptance of every path spelling by every tool. A resource-using example must identify its tool's accepted syntax, not label mixed-separator Windows verbatim paths universally usable.

### D2. Apply a position-aware whitelist without resolving during validation

Pass the element position or a first-element flag into placeholder checking. The first element admits only `port`, `baud_rate` and `image`; later elements also admit `tool_dir`. Use the existing `invalid(document, ...)` path, preserving target identification and adding a clear `{tool_dir}`-is-argument-only explanation for position failures. Retain case sensitivity, unmatched/nested brace refusal and empty-argument rules.

No declared field is rendered in the loader. Do not scan `image` paths as templates. Existing plugin/package bytes and plugin-check report members remain unchanged. Update rustdoc that currently says three placeholders without introducing an installed-tool requirement for any loader consumer.

Alternative: recognizing four names globally and rejecting the first later would split one authoring rule across validation and execution and permit invalid documents through offline checks.

### D3. Render around exactly one resolver result after the pre-hook

The execution shape becomes:

```text
lease -> lease_port -> pre-hook
                      |
                      v
             render command[0] once
                      |
                      v
                tools::resolve once
                      |
                      v
           derive parent only if referenced
                      |
                      v
             render command[1..] once
                      |
                      v
          spawn the already-selected path
                      |
                      v
                   post-hook
                      |
                      v
              outer release -> report
```

Carry the original command and settled render inputs (`port`, baud-rate text and the existing displayed image text) through `run_sequence` to the child-start boundary. `run_child` can own first-element rendering, resolution and later-argument rendering. Retain both the rendered request string and `ResolvedExecutable` for diagnostics, and pass `&resolved.path` directly to `Command::new`. Do not construct an already-rendered argv only to pass it into another resolver-taking entrypoint.

Keep release outside the entire fallible sequence. Preserve the empty-command safety refusal in the private child entrypoint even though validated documents cannot be empty. Adapt its existing unit-test callers to the new input shape without weakening request/selection/cause assertions. Pre-hook failure returns before lookup; resolution, parent derivation, startup and child failures skip the post-hook and all reach the existing outer release.

Alternatives: resolving before the lease/pre-hook changes observable failure precedence and fails for program templates using the leased port; resolving twice can mismatch resources and the spawned tool; rendering all elements then replacing `{tool_dir}` in their results would rescan inserted values.

### D4. Derive a native parent, without filesystem work or duplicate source rules

Use `resolved.path.parent()` and borrow the result; a small private accessor on `ResolvedExecutable` is acceptable but no separate stored `tool_dir` or public `Source` is needed. This applies identical logic to all resolver sources and retains path-component semantics, rather than promising byte-for-byte preservation of arbitrary redundant separators.

For commands whose original argument templates contain `{tool_dir}`, reject a missing parent or an empty `as_os_str()` with `config-invalid` naming the rendered request, selected candidate and placeholder, plus an explicit-path recovery hint. `.`/`..` and native roots need deterministic tests, not `unwrap`. A non-empty Windows drive prefix is a valid value. No extra cwd lookup or filesystem precheck is introduced.

Do not derive or validate a directory for commands that lack an original `{tool_dir}` argument. An inserted image or port containing the text `{tool_dir}` does not create demand. For validated templates, demand can be identified in the original argument templates without scanning a rendered value; the once-per-element rule concerns execution-time substitution, not validation or a literal original-template presence check.

Alternative: canonicalizing the selected executable can move resource roots across links, introduces new failure paths and changes explicit-relative behavior. Falling back to `.` for an empty parent hides an unusable candidate and makes literal slash suffixes misleading.

### D5. Preserve native tool-directory encoding, not unrelated image behavior

Keep the first rendered program a `String` because its three existing substitutions already use text and the resolver accepts that request. Produce later arguments as `OsString`. Scan each original UTF-8 template once and append literal spans, existing textual values or the tool directory's `OsStr` to the output. Never use `display`, `to_string_lossy` or `to_str` for the injected tool directory. UTF-8 template spans appended to native strings preserve ordinary text on both host families.

The scanner must not traverse an output buffer. Any placeholder-like content in a port, image or directory remains data. Keep the existing image display conversion, report encoding, process-stream decoding and status formatting unchanged; repairing them is not authorized by this change. Share the small scanning logic or render-value handling as appropriate, rather than introducing independent brace grammars.

Alternative: keeping `Vec<String>` forces a Unicode conversion or rejects native installation/PATH names that the existing resolver can launch. Changing all path/report encodings simultaneously would expand compatibility scope beyond the new placeholder.

### D6. Keep the fixture to one resource read

Reuse `crates/hand/tests/download_tools.rs` and its existing copied-install harness, stand-in and argv/report/cleanup assertions. Extend the existing ordinary argv success case with `{tool_dir}` rather than adding another argv recorder. Add offline cases to the existing plugin-check table and small unit-test tables beside the changed validator, renderer and parent helper.

Extend only `crates/test-support/src/fixtures/process_fixture.rs` with a minimal `download-resource <path>` mode: receive the path through `args_os()`, read that exact native path and write its contents to stdout. A read failure returns a useful resource-read error and nonzero status through the existing fixture entrypoint. Dispatch the mode before the existing Unicode argument collection; leave all other modes unchanged.

There is no binary argv format or parser, run marker, configurable argument index, record/output file, new environment control or exit-code control. Successful captured contents prove actual resource use; a resource-specific child error plus `device-provision-failed` proves the missing-resource case reached the tool. The resource success and failure integration cases exercise the mode directly, so no separate fixture protocol suite is needed.

The existing build script already tracks this source and builds the native OUT_DIR fixture. No build-script, Cargo metadata, fixture-export, installed-bin or ownership-harness changes are planned. No global environment mutation or nested Cargo invocation is introduced. Reconcile neighboring fixture work only within these boundaries; widening ownership still requires approval.

### D7. Test the delta, reuse unchanged regression coverage

Use a compact set of approximately 6-8 new test functions or small tables, plus a few existing-case extensions. This is a sizing guide, not a hard count or permission to omit a contract. Avoid multiplying independent dimensions into a new end-to-end matrix.

| Layer | Focused coverage |
| --- | --- |
| Validator table | Later-element acceptance, first-element rejection with document/target/placeholder, repeats/mixed values and wrong case. Reuse existing unknown-name, malformed-brace and empty-command tests. |
| Renderer table | Literal prefix/suffix and separators, repeated/mixed placeholders, inserted braces in image/port/directory, original first-element values and empty arguments. Compare native `OsString` results directly, including Unix non-UTF-8 and Windows non-Unicode units; no special filesystem installation or raw-record protocol. |
| Parent table | Synthetic absolute/relative and `..` paths, empty/no parent, no new directory validation without the placeholder, and Windows drive/verbatim paths. Check lexical results without creating links or doing filesystem discovery. |
| Offline CLI table | Extend plugin check for a valid resource template with no installed tool/resource and invalid first-element placement. Retain existing report and no-daemon assertions. |
| Resource success table | Bundled, PATH and explicit-relative sources each read known contents from the exact rendered argument. The bundled row also has a PATH competitor with different contents to catch an incorrect directory binding. Reuse success-report, hook-order and release assertions in these runs. |
| New failure paths | Missing resource with a failing release (tool error wins); demanded empty/no parent (no child or post-hook); pre-hook failure with a broken tools location (hook error wins). Each checks one release, empty failure stdout and skipped post-hook. |

Reuse the existing ordinary argv observation to prove one rendered `{tool_dir}` argument reaches the process separately and unchanged. Existing resolver tests already cover PATH order/relative/empty entries, native suffixes, HOME/CWD, explicit overrides, discovery/ambiguity and broken tools. Existing download cases cover no retry, output modes, status/tails and first-failure precedence. Preserve and run them; do not duplicate their matrices just because the command can now contain another placeholder. Adapt existing startup unit callers as necessary without weakening assertions.

Review the child-start call chain for one resolver invocation and one selected result shared by directory rendering and spawn. Do not add resolution counters, production injection points or a framework for proving this structural invariant.

Windows drive/verbatim/mixed-separator literal behavior belongs in the small native unit tables. Resource-success runs use accepted native spellings and never normalize the received argument in the fixture or assertion. This proves resource access without introducing a tool-path-compatibility survey or implying that every tool accepts every slash spelling. The documented path-syntax responsibility remains unchanged.

The original acceptance plan names native Windows, Linux and macOS, with checked cleanup after every owning run and all four direct workspace Cargo checks. On 2026-11-23, Qi3 Huang waived only this change's native macOS host checks and authorized closeout with the incomplete-task warning recorded in `tasks.md`. Windows/Linux checks remain required, task 3.4 stays unchecked and macOS execution remains Not verified; target compilation is not a replacement. Product macOS support and the same native substitution rule are unchanged. Stand-ins do not prove hardware, driver or publication correctness. No unrelated production or ownership-harness fixes are included.

## Risks / Trade-offs

- [A tool rejects literal mixed-separator/verbatim resource paths] -> Document the tool's path-syntax responsibility, test literal units directly and prove resource reads with accepted native spellings. Do not advertise the slash example as universally usable or build a compatibility survey. Portable path-expression/normalization support remains outside this change; no hidden platform rewrite is allowed.
- [A renderer conversion loses native path units] -> Use `OsString`/`OsStr` injection and direct native-unit comparisons in renderer tests; isolate the existing image conversion rather than copying it to tool directories.
- [Two lookups select inconsistent resource and executable locations] -> Keep a single selected result at the resolve/spawn boundary and review all private child callers.
- [Directory checks change old command failures] -> Demand derivation only from original `{tool_dir}` argument templates and retain tests for commands without it.
- [Filesystem links or candidates change after lookup] -> Preserve ordinary resolver/startup behavior; no security, checksum or race-free execution guarantee is added.
- [Neighboring coverage work touches the shared fixture] -> Extend one distinct mode, preserve all existing modes and reconcile only within declared source boundaries.
- [A required host or native check is unavailable] -> Leave its task unchecked and execution Not verified. The sole closeout exception is Qi3 Huang's 2026-11-23 macOS host-check waiver recorded in `tasks.md`; it permits archive with that warning, not a fabricated host PASS or another check's waiver.

## Migration Plan

1. Review this planning-only proposal and delta before implementation. No main spec, code or package content is changed by proposal creation.
2. Implement validation, single-selection rendering, native injection, focused tests and aligned docs together. No installer, IPC or DUT migration is needed.
3. Users adopt `{tool_dir}` only on supporting Hand versions and with resources installed for the selected tool. Keep tool-relative resource layouts compatible across chosen installations; no machine-specific absolute directory is required.
4. Rollback restores the original three-placeholder host. Existing templates remain usable; documents adopting `{tool_dir}` must be reverted or used with a newer host. There is no persistent state to roll back.
5. Record native host/checkout/commands/outcomes normally before calling the implementation complete. Commit, push, merge, spec sync and archive are separate user-authorized operations, not consequences of green local checks.
