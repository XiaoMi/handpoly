# Proposal

## Why

`hand --version` prints `hand 0.0.0` for every build: the four product crates never
inherited the workspace version, and nothing in the binary records which commit it
was built from. Two builds a week apart are indistinguishable, the README's rule that
the daemon and the CLI are "the same version" has nothing to compare, and the skill
manual's claim that `hand --version` "names the build" is not true.

## What Changes

- `hand --version` prints `hand <version> (<commit>)`, where `<commit>` is the short
  hash of the `HEAD` the binary was built from. A build from a tree with no git
  checkout (a source tarball, a crate package) prints `hand <version>` with no
  parenthesised part, as ripgrep, cargo and rust-analyzer do, rather than inventing
  a placeholder.
- The commit is read by a `crates/hand/build.rs` that runs `git rev-parse --short HEAD`
  and emits it as a `rustc-env`; no third-party crate is added. A failed or empty `git`
  answer emits nothing and lets the build continue.
- The four product crates (`hand`, `hand-contracts`, `hand-control-link`, `hand-daemon`)
  inherit `version.workspace = true`, so `hand --version` reports the `0.1.0` the root
  `Cargo.toml` already declares. `Cargo.lock` records the new versions.
- `version_is_reported` in `crates/hand/tests/cli_shape.rs` asserts the exact line
  against the commit the test's own `git rev-parse --short HEAD` reports, and a unit
  test covers the no-commit shape.

## Capabilities

### New Capabilities

_None._

### Modified Capabilities

- `cli-conventions`: add a requirement that the `--version` line names the build -
  the package version followed by the short commit when the build had a git checkout,
  and the package version alone when it did not.

## Impact

- `crates/hand/build.rs` (new), `crates/hand/Cargo.toml` (`build = "build.rs"`,
  `version.workspace = true`), `crates/hand/src/cli.rs` (`version` attribute).
- `crates/contracts/Cargo.toml`, `crates/control-link/Cargo.toml`,
  `crates/daemon/Cargo.toml`: one `version.workspace = true` line each.
- `Cargo.lock`: four workspace entries move from `0.0.0` to `0.1.0`; the
  `--locked` commands in `README.md` and `doc/testing.md` depend on the lock being
  committed.
- `crates/hand/tests/cli_shape.rs`: one test tightened, one unit test added.
- No IPC method, error kind, board protocol or daemon behaviour changes. `hand --skill`
  and `hand --help` output are unchanged.
