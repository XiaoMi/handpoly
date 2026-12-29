# Proposal

## Why

Hand already installs programmer binaries, but users must find their installation paths or configure PATH before product download commands can use them. A bare name such as `probe-rs` should use the tool paired with the running Hand installation, making product configurations portable between users and native hosts.

## What Changes

- Resolve the rendered first element of `download.targets[].command`: explicit paths retain their existing behavior; bare names prefer the current installation's bundled tools, then the caller's PATH.
- Support the observed `tools/<package>/<binary>` installation layout without embedding usernames, package-directory names, tool versions or a probe-rs-only exception. On Windows, `probe-rs` locates `probe-rs.exe`; Linux offers the same capability with native binaries.
- Fail clearly on duplicate bundled candidates, discovery errors, missing commands and selected tools that cannot start. Never retry another version after a tool has been selected or run.
- Keep lookup inside the existing leased download sequence; preserve argument boundaries, hooks, child I/O, exactly-once release and the eleven-member success report. Do not mutate PATH globally or for the programmer.
- **BREAKING**: when a bundled tool and a PATH tool share a bare name, the bundled tool wins. Implicit Windows current-directory/application-directory lookup is not a fallback; an explicit path or a directory explicitly configured in PATH remains the user's opt-in.
- Scope is `hand download` only. Tool installation/upgrades, version management, terminal-wide aliases, automatic tool resource arguments, shell/interpreter integration and other external-command callers are out of scope.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `product-plugin`: define download executable resolution and its diagnostics, clarify that arguments stay verbatim while the rendered executable may resolve to an installation or PATH file, and preserve the leased failure/cleanup contract.

## Impact

- Production: `crates/hand/src/download.rs`, a private CLI tool resolver, module wiring and small native filename/PATH helpers under `crates/hand/src/sys/` where necessary. No daemon configuration-loader behavior, IPC, board protocol, CLI flags, error kinds or success-report members change.
- Tests: a shared native tool-resolution suite using sandboxed installed CLI copies, the existing compiled dev-only process fixture and daemon stand-in. Add only the fixture behavior needed for argument/source observations and failure cases; never ship a helper executable.
- Documentation: download usage in `README.md`, decisions in `doc/design.md`, and native verification instructions in `doc/testing.md`.
- The installed Windows layout and `~/.hand/index.json` were inspected; the index describes archives, not executable mappings. Release/installer sources are not present in this checkout. No release-format change is required: test native binaries in the same layout on Windows/Linux, without claiming release publication or hardware flashing has been verified.
- `cover-download-on-windows` remains a separate test-coverage change. This change must prove its new behavior on every native host without relying on that change being complete or converting the entire legacy download suite.
