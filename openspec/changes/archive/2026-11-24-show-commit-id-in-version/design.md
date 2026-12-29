# Design

## Context

See proposal.md - Why. The relevant shape today:

- `clap` renders `#[command(version)]` from `CARGO_PKG_VERSION`, which is `0.0.0`
  for `hand` because `crates/hand/Cargo.toml` does not inherit
  `[workspace.package] version = "0.1.0"`. `hand-contracts`, `hand-control-link` and
  `hand-daemon` have the same gap; `hand-test-support` already inherits it.
- The only existing test, `version_is_reported`, asserts `starts_with("hand ")`.
- The repository is built from a git checkout on every host that runs the checks in
  `doc/testing.md`, including worktrees (`.git` is a file there, not a directory).
  The `--locked` commands in `README.md` and `doc/testing.md` require `Cargo.lock` to
  match the manifests.
- `hand-test-support` already carries a `build.rs`, so the workspace has the pattern;
  `unsafe_code = "deny"` is a workspace lint for the crates, and a build script needs
  no `unsafe` here.

## Goals / Non-Goals

**Goals:**

- `hand --version` names the commit unambiguously when the build had a git checkout,
  and degrades to the package version alone when it did not, with no placeholder.
- The version printed is the `0.1.0` the root manifest declares, on every crate.
- No new dependency; the build script runs `git` and nothing else.

**Non-Goals:**

- A `-dirty` suffix. Mainstream Rust tools (cargo, ripgrep, rust-analyzer) omit it:
  it costs a `git status` per build, needs `rerun-if-changed=.git/index`, which
  forces a rebuild on every stage, and is unreliable where `.gitattributes` or
  permissions make a clean tree look dirty. The commit alone is what a bug report
  needs; a developer who built from a dirty tree knows it.
- Commit date, branch or `git describe` output. None of them answer "which commit".
- Reporting the daemon's own build. `hand daemon status` has no version field; the
  README's "same version" rule would benefit from one, but that is an IPC change and
  belongs to its own change.
- Reading `.cargo_vcs_info.json`. This project installs from a checkout, not from a
  crate package, and the no-commit shape covers that case honestly without a second
  source to keep consistent.

## Decisions

### Read the commit in `crates/hand/build.rs`, not through a crate

`build.rs` runs `git rev-parse --short HEAD` from `CARGO_MANIFEST_DIR` and prints
`cargo:rustc-env=HAND_COMMIT=<short>`. `vergen`, `shadow-rs` and `built` pull in
`git2`/`libgit2`, which packagers dislike and which is a large dependency for one
string. The script is fifteen lines of std.

`--short` is left to git (ripgrep pins `--short=10`; rust-analyzer uses `%h`, which
is the same thing). Git starts at seven hex digits and lengthens only when the
repository has a prefix collision, so the output stays as short as the repository
allows and `git rev-parse <short>` resolves it.

### A failed `git` emits nothing, and the code treats the variable as optional

When `git` is absent, exits non-zero, or prints an empty string, the script prints a
`cargo:warning` and emits no `rustc-env`. `cli.rs` reads `option_env!("HAND_COMMIT")`
and renders the parenthesised part only when it is `Some`. This is the ripgrep and
rust-analyzer shape, and it is what makes "no commit" a non-event rather than a
sentinel string that every reader has to know to ignore. The alternative, emitting
`unknown`, was rejected because it tells the user a commit exists when it does not.

The build never fails for want of a commit: a tarball build is a legitimate build.

### `rerun-if-changed` on the `.git/HEAD` found upwards from the manifest, and on the ref it names

The script walks up from `CARGO_MANIFEST_DIR` until it finds `.git/HEAD` and emits
that path as `rerun-if-changed`, as rust-analyzer's `set_rerun()` does. `HEAD`
alone is not enough: in a normal checkout it holds `ref: refs/heads/<branch>`, which
a new commit does not touch, so watching it would re-run the script on a branch
switch but not on a commit. The script therefore reads `HEAD` and also watches
`<gitdir>/<ref>` when it names one, which is the file a commit, rebase or checkout
rewrites. A detached `HEAD` holds a bare hash and names no second file, and `HEAD`
itself changes then. In a linked worktree `.git` is a file, so no `.git/HEAD`
exists on the walk at all; that is acceptable: the script still answers correctly
whenever it runs, and the one case it misses is a commit or branch switch that
leaves the rebuilt binary on the previous commit until the next edit to
`crates/hand`. The alternative, `git rev-parse --git-path HEAD`, resolves the real
path at the cost of running git twice and of emitting a path outside the package,
which cargo accepts but which makes the fingerprint depend on a path that moves
between machines. Not worth it for the worktree case.

When no `.git/HEAD` is found, the script prints a `cargo:warning` so a tarball build
says once why the version line has no commit.

### `version` becomes a function so `--help` agrees with `--version`

`#[command(version = version_line())]` with

```rust
fn version_line() -> String {
    match option_env!("HAND_COMMIT") {
        Some(commit) => format!("{} ({commit})", env!("CARGO_PKG_VERSION")),
        None => env!("CARGO_PKG_VERSION").to_owned(),
    }
}
```

clap uses the same string for `--version` and for the version line of `--help`, so
the two cannot drift. The function is `pub(crate)` only if the unit test needs it;
otherwise it stays private and the test drives the formatting through a helper that
takes `Option<&str>`, so the no-commit shape is exercised without building a tree
without git.

### Workspace version inheritance on the four product crates

One `version.workspace = true` line in each of `hand`, `hand-contracts`,
`hand-control-link` and `hand-daemon`, placed after `name` as `hand-test-support`
does. `Cargo.lock` is regenerated by the next `cargo build` and committed; without
that, `cargo install --path crates/hand --locked` fails with a lock mismatch.

The alternative, bumping the workspace version to `1.0.0` or similar, is out of
scope: the version number is a release decision, and this change only makes the
declared one reach the binary.

## Risks / Trade-offs

- [A branch switch in a worktree leaves a stale commit in the binary until the next
  edit] -> Accepted, as described above; `cargo clean -p hand` or any edit fixes it,
  and the proposal's goal is to tell builds apart, which it does.
- [`version_is_reported` runs `git` itself, so a test environment without git would
  fail] -> The test already runs under a checkout, and every documented check host
  has git; a tree without git is covered by the unit test, not the integration test.
- [`--locked` commands break if `Cargo.lock` is not committed with the manifest
  change] -> The tasks list the lock update explicitly and the verification runs
  `cargo build -p hand --release --locked`.
- [The build script adds a `git` subprocess to the first build of `hand`] -> It runs
  once per fingerprint change, not per compile; ripgrep and rust-analyzer accept the
  same cost.
