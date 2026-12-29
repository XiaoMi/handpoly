# Design

## Context

See `proposal.md` for motivation and `specs/product-plugin/spec.md` for the behavior contract.

- `crates/hand/src/download.rs::run` selects the target, settles local inputs, checks channel state, lends a channel, renders argv and runs the hook/child sequence. `run_child` currently passes `program` directly to `std::process::Command`; startup failures are already inside the exactly-once release path.
- `hand_daemon::plugin` validates and carries the argv template. `hand plugin check`, setup and other loader consumers must not gain a dependency on the host's installed programmers.
- The observed install is `~/.hand/hand.exe` with `tools/probe-rs-x86_64-windows/probe-rs.exe` and sibling licenses/resources. `index.json` contains archive OS/architecture/version metadata but no binary-name-to-path map. Release/installer source is absent from this repository; do not invent an index schema change.
- Shared CLI modules dispatch platform details through `crates/hand/src/sys/mod.rs`, not scattered platform branches. `hand-test-support` already builds a native std-only process fixture in OUT_DIR, and the test sandbox and control stand-in have shared Windows/Unix transports and checked cleanup.
- The legacy `crates/hand/tests/download.rs` still has a whole-file Unix gate and shell programmers. `cover-download-on-windows` plans that suite's conversion; new-feature acceptance cannot wait for it or rely on a cfg-excluded Windows run.

## Goals / Non-Goals

**Goals:**

- Keep executable resolution private to the CLI execution layer and independently testable with supplied filesystem/PATH inputs.
- Bind tools to the running installation, not to HOME, the launch directory or whichever other Hand a PATH search finds.
- Preserve existing lease ownership and error precedence; only the executable passed to child creation changes.
- Exercise the production installation-root lookup through copied native CLI binaries on Windows and Linux.

**Non-Goals:**

- No process-wide or child PATH prepending, daemon changes, cache, new dependency, persistent configuration, public resolver API or test-only production override environment variable.
- No recursive tool discovery, mixed-platform/version selection, checksum enforcement, resource-directory rewriting or new shell/file-association/interpreter launcher.
- No full conversion of the legacy download suite and no assumption about uninspected release publication. The user's host ruling makes Windows and Linux the required native acceptance hosts; retain the shared Unix implementation without adding platform forks.

## Decisions

### D1. Resolve at child execution, after the pre-hook

Add a private resolver module, tentatively `crates/hand/src/tools.rs`, and call it from `run_child` after argv has been rendered. Keep `run_sequence`, its pre-hook and post-hook order, and the outer release/error precedence intact. Return a selected executable as a path-backed value, retaining the requested command for diagnostics; pass `argv[1..]` unchanged to `.args()`.

This keeps the feature out of the plugin loader and preserves existing pre-hook/startup-failure behavior, including templates that use `{port}` in the first element. Preflight lookup before the lease was rejected: it changes hook/cleanup ordering and cannot generally resolve an executable whose template depends on the lease port. Correct the existing overbroad comments about all local failures being pre-IPC; do not implement a new preflight policy to make those comments true.

The existing argv-verbatim requirements need the explicit spec amendments in this change, because the executable can now be an absolute resolved path. The general plugin reference rule still governs schema path members such as `script` and `image`; an embedded command executable continues its existing execution-time path behavior and is not rebased by the loader.

### D2. Explicit paths are an escape hatch

Classify the rendered program using native path semantics. Absolute paths, paths containing a native separator, and Windows prefixed paths bypass name lookup; `.` and `..` are paths, not tool names. Retain relative-path execution against the caller's working directory and leave explicit-path spawning behavior unchanged. Do not normalize a missing explicit path into a bare filename, expand `~`, trim spaces or interpret environment-variable references.

This preserves existing configurations and gives users a way to select a non-bundled version. Rebasing to `plugin.json` or introducing a new `--tool` option was rejected as unrelated compatibility/API work.

### D3. Discover tools beside the resolved running executable

For bare names, resolve/canonicalize `std::env::current_exe()` and derive its parent directory, then inspect only `tools/<direct-package-directory>/<native-filename>`. Follow ordinary filesystem links when identifying the running executable and regular-file candidates; this is not an installation-integrity or symlink-security feature. Keep filesystem paths as Path/OsString values rather than lossy strings.

The archive directory name is an opaque package label. Inspect all direct package directories, collect matching regular files and sort paths for stable ambiguity diagnostics. Do not parse versions or guess OS/architecture from directory-name suffixes. With one candidate, select it even if it later cannot execute; do not silently substitute PATH because its binary format or execute permission is broken. Several matches are a configuration error. A missing tools directory or missing candidate permits PATH fallback; other enumeration/metadata errors fail closed and retain their cause. Non-package files and directories masquerading as executable candidates are ignored, not executed.

This supports the observed packaging without a probe-rs-only table and remains valid when a package directory is renamed. A hardcoded `~/.hand` root would mix installations; recursive discovery could select resources or arbitrary nested binaries; parsing the release index would require executable mappings it does not contain.

Layout assumption: each installed package places its native executable directly in one package directory under `tools`. Other nested layouts, selecting among multiple package versions, and selecting among multiple host architectures are explicitly outside this first version. Ambiguity is diagnosed rather than guessed, and an explicit path remains available.

### D4. Resolve PATH explicitly, not by launching a bare Windows command

When bundle lookup yields no candidate, snapshot the caller's PATH and working directory and iterate configured PATH directories in order using `std::env::split_paths`. Convert a selected PATH executable to an absolute path before passing it to `Command`, without changing the child's inherited PATH or working directory. Preserve native configured relative/empty-entry meaning; an unset PATH supplies no directories. Do not append implicit working-directory, Hand-directory, Windows system-directory or default PATH searches.

Native filename and candidate eligibility details belong in small helpers behind the existing `sys` boundary. Windows maps an extensionless binary name to `<name>.exe` and uses explicitly suffixed names literally, relying on native filesystem case rules; Unix uses the requested filename and native executable eligibility for PATH candidates. No PATHEXT-driven shell/file-association feature is added. Missing/non-file PATH entries do not win; retain useful access/discovery causes when reporting an unsuccessful lookup. Once a usable candidate is selected, a subsequent startup failure is final rather than a reason to try the next PATH directory.

Merely prepending package directories to child PATH was rejected: it leaks the override to the tool's descendants, allows native Windows implicit locations to interfere, and makes duplicate selection depend on directory enumeration. Calling `Command::new(bare_name)` as fallback was also rejected because its implicit Windows search locations violate the aligned lookup contract.

### D5. Preserve output and improve failures only

Use `config-invalid` for resolver/discovery/startup errors, retaining the request spelling, search location or selected path, and the underlying reason. Missing-tool hints offer repair of the Hand tools install, installation into PATH, or an explicit executable path; ambiguity hints offer cleanup or an explicit path. Keep nonzero/signal status handling and the 2000-byte failure tails unchanged; no post-hook or alternative tool is run after failure.

The success report remains exactly the existing eleven members. Do not print lookup progress or a success-path diagnostic that contaminates JSON mode or changes streaming behavior. Reporting a new executable-path field or adding a diagnostic CLI command is deferred; users can identify the selected path from startup errors and override it explicitly.

### D6. Test native processes in isolated installation layouts

Add `crates/hand/tests/download_tools.rs` without a whole-file platform gate. Copy `CARGO_BIN_EXE_hand` into each sandbox's install directory and copy the existing native OUT_DIR fixture into package and PATH directories under the requested tool filename. Drive the copied CLI with the existing ownership-aware command wrapper and the control stand-in, retaining isolated configuration/runtime/state/HOME and an explicitly controlled PATH. Use an absolute CLI launch path so removing PATH does not prevent test startup.

Extend the std-only dev fixture only with a download-tool mode needed to record arguments, selected executable location, inherited PATH/current directory and a requested exit status. It remains a dev-only fixture, not an installable or released tool, and tests must not invoke Cargo recursively. Existing fixture modes can be reused where their observations suffice. A malformed executable file provides a native startup-failure case; a file in place of `tools` provides a deterministic discovery-error case on all hosts. Permission-only cases may have native supplemental tests but cannot replace those shared assertions.

Cover unique bundle lookup with no PATH, bundle-over-PATH, PATH ordering and absent bundle, multiple packages, broken selected binary without fallback, nonzero status without retry, missing tool, explicit absolute/relative paths, native suffixes, different installation/HOME/CWD, nested resource exclusion, implicit-local-search exclusion and explicitly configured relative PATH entries. Assert later argument boundaries, inherited environment, unchanged report/output, pre-hook-before-resolution, post-hook skipping, first-error precedence and exactly-once release. Check explicit bounded sandbox/stand-in shutdown after business assertions on every owning path. Do not modify `target/debug/tools`, the real `~/.hand` or global environment.

A unit-testable resolver accepts supplied installation/PATH/current-directory inputs internally; production passes real inputs and exposes no override. Native Windows/Linux execution of the shared suite is required, followed by the workspace fmt, clippy, tests and rustdoc checks. Stand-ins prove orchestration and lookup, not probe drivers, physical flashing or published package contents.

## Risks / Trade-offs

- [Users relied on a same-name PATH version or implicit Windows local lookup] -> Mark the priority/search change as breaking in the proposal and user docs; keep explicit paths and explicitly configured PATH directories as opt-ins.
- [Multiple versions or foreign-architecture packages exist under one tools directory] -> Fail with sorted candidate paths instead of choosing by labels or attempting binaries until one works.
- [Installer layout changes outside this repository] -> Document the bounded layout, keep executable discovery independent of package labels, and require explicit follow-up before supporting another layout. No installer/publication work is silently included.
- [Binary changes between lookup and spawn] -> Keep startup failures final and diagnostic; no checksum/race-free execution guarantee is claimed.
- [Tools need DLLs, target definitions or other resources] -> Preserve executable location and inherited working directory/environment; do not promise resource discovery or inject extra arguments. Treat integration resource needs as separate work.
- [New tests interfere with neighboring coverage work or shared build output] -> Use a separate feature suite, isolated copied installations and the existing dev-only fixture. Reconcile common fixture edits if the neighboring change lands first, without weakening either suite's assertions.
- [A required native host is unavailable] -> Leave that execution not verified and acceptance incomplete; target compilation does not replace it and no platform capability is silently deferred.

## Migration Plan

1. Implement the resolver, integration, feature suite and documentation together; no product document or installation metadata migration is needed.
2. Keep explicit configurations working unchanged. Users can replace a full installed path with a bare command when the paired installation has one unique native candidate; retain explicit paths when they need another version.
3. Validate on native Windows/Linux using the declared direct Cargo checks before treating runtime support as accepted. Separately state any actual installed-probe smoke test and its host; no hardware success is inferred from fixtures.
4. Rollback restores the previous executable-start behavior; configurations using explicit paths remain valid. Users of newly supported bundled bare names would again need PATH setup or explicit paths on the older binary.
