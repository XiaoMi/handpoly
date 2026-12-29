# Proposal

## Why

Download tools often require adjacent resources, such as probe-rs chip definitions, but the current argv template cannot refer to the directory of the executable selected by bundled, PATH or explicit-path resolution. `{tool_dir}` removes machine-specific resource-directory strings without adding environment interpolation or pretending that HPKG carries those host resources.

## What Changes

- Add `{tool_dir}` to `download.targets[].command` arguments, never to its first element; invalid placement follows the existing document/target `config-invalid` validation path.
- Define its value as the native parent path of the exact executable candidate passed to process creation. Retain existing lookup priority, explicit-relative execution bases and link handling; do not canonicalize the selected tool again.
- Use literal template substitution, not `Path::join` on template suffixes: preserve surrounding text, separators, `..`, option prefixes and repeated placeholders. Every element remains one argv value, and inserted values are never scanned again.
- After a successful or skipped pre-hook, render the executable with the three existing values, resolve it once, then render arguments with all four values. Preserve native encoding for injected tool-directory paths and preserve existing substitutions and reports.
- Preserve hook order, error kinds, no retry/fallback after selection, exactly-once release, first-failure precedence, child I/O and the eleven-member report.
- Add small validation/rendering/parent-path test tables and a few native resource-use and failure cases, reusing existing download regression coverage. Check native encoding and Windows literal path semantics in unit tests, without custom argv recording or a repeated resolver/output matrix. Resource availability and the tool's accepted path syntax remain tool/installation responsibilities, not Hand prechecks.
- This is additive for existing valid templates. Older Hand versions reject `{tool_dir}`; adopting it requires a supporting Hand version.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `product-plugin`: extend argv-template validation, specify selected-tool-directory substitution and single-resolution/two-stage rendering, while preserving download execution and cleanup contracts.

## Impact

- Production scope: `crates/daemon/src/plugin.rs` validation and rustdoc; `crates/hand/src/download.rs` rendering and the resolve/spawn boundary; a private parent-path accessor and tests in `crates/hand/src/tools.rs` if needed. No executable lookup policy changes.
- Test scope: `crates/hand/tests/download_tools.rs`, `crates/hand/tests/plugin_check.rs`, inline unit tests beside the changed helpers, and one minimal resource-reading mode in `crates/test-support/src/fixtures/process_fixture.rs`. Reuse ownership-aware sandboxes, stand-ins and existing assertions; no binary argv protocol, marker/control framework or special non-Unicode filesystem setup. Do not convert the legacy download suite or depend on `cover-download-on-windows` completion.
- Documentation: `doc/design.md`, `doc/testing.md` and the download section of `crates/hand/src/skill.md`.
- Out of scope: environment-variable or tilde expansion, `{plugin_dir}`/`{document_dir}`, automatic resource injection/search/checks, installation/version management, package or release-format changes, IPC/board protocol/CLI flags, and unrelated image-path encoding changes. No new production dependency or public resolver API.
- Status: implementation, independent review and final closeout checks are complete; task 3.5 passed on native Windows/Linux and the delta is synced to the main spec. Closeout proceeds with the single human-approved incomplete task 3.4, not a claim of full three-host execution. Qi3 Huang explicitly authorized closeout on 2026-11-23 with a waiver limited to this change's native macOS host checks, recorded in `tasks.md`. Native Windows/Linux checks remain required; macOS remains supported but its native execution is Not verified and task 3.4 stays unchecked. Spec sync, archive, commit, push and an MR to `main` are authorized; MR merge, CI protection and hardware success are not implied.
