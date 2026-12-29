# Proposal

## Why

`crates/hand/tests/download.rs` gates all 46 cases to Unix because its fake programmer is a shell, leaving the cross-platform production download path without Windows end-to-end coverage. Shell expansion also obscures the existing no-shell, argument-boundary contract.

## What Changes

- Replace shell programmers with a compiled Rust fake programmer from the dev-only test-support library and run one shared download suite on both platforms.
- Retain only genuine Unix-specific cases behind individual gating; add a Unix signal-death case rather than claiming it already exists.
- Cover exact argv, target selection, hooks, startup/nonzero failures and exactly-once lease release, plus empty arguments, quoted/trailing-backslash arguments and space/Chinese paths.
- Add stdin-EOF and simultaneous large stdout/stderr coverage, verifying the existing 1 MiB captures and 2000-byte error tails without weakening byte-level output assertions.
- Ensure a clean focused `cargo test -p hand --test download` builds the fixture without nested Cargo, shell interpreters, stale target files or an installable helper bin.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. This is test coverage for the existing `product-plugin` download requirements, not a product behavior change; `skip_specs: true` is intentional. No capability specification is invented just to satisfy validation.

## Impact

`crates/hand/tests/download.rs`, `crates/test-support/` fake-programmer source/build discovery and fixture self-tests, and download test instructions in `doc/testing.md`. The lifecycle sibling introduces the dev-only support library and bounded command/cleanup helpers first; this change extends them serially. Verification uses direct native Cargo commands and ordinary review, without Python scripts, manifests, scope tooling or a replacement runner. No production download changes, shell-based Windows substitute, installed/released helper binary, new board/IPC method, or public error kind.

Windows device-setup board-success/local-write-failure remains an explicitly out-of-scope coverage follow-up, not a native-host verification deferral. Hardware flashing is not claimed by stand-in coverage. Native Windows/Linux/macOS execution remains required even when a host is unavailable; compile-only checks do not replace it. Results name the tested checkout, host, commands and outcomes normally, not through an external evidence protocol.
