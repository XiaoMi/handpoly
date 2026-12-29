# Design

## Context

See `proposal.md` — Why. What shapes the approach, observed at this checkout:

- `openspec/specs/test-verification/spec.md` requires the four Cargo gates to run directly (no wrapper script, custom runner or evidence service), requires native Windows for the protected gate, and keeps failed, interrupted or incomplete runs from counting as passed.
- `doc/testing.md` sets `TMPDIR=/tmp` on Linux so Unix-socket paths fit the platform limit and states that there is no whole-workspace watchdog.
- The workspace holds 672 test functions at this checkout, 360 under `src/` and 312 under `tests/`. `cargo test --workspace` runs all of them on each host; the `windows_*` files exist only on Windows.
- `firmware/cmake/version.cmake` derives `HAND_FW_VERSION` from `git describe --tags --match "fw-v*"` at configure time; `openspec/specs/firmware-version/spec.md` requires the tagged describe form when an `fw-v*` tag is reachable.
- `firmware/cmake/dap.cmake` fails configure if `lib/debugprobe` is not at its pinned commit.
- `.gitattributes` pins LF for Rust sources, manifests and everything under `openspec/fixtures/`, so a Windows checkout keeps the bytes the gates and fixture comparisons expect.
- `doc/design.md` states the toolchain floor is declared as `rust-version` in `Cargo.toml` and that the repository has no `rust-toolchain.toml`; no `rust-version` field exists today.
- The main repository is 73 commits with no `fw-v*` tag yet; the checkout here has no initialized submodules and no local firmware build. No workflow exists under `.github/`.

## Goals / Non-Goals

**Goals:** A provider-native pipeline that runs the workspace gates on native Linux and native Windows and compiles the firmware from a clean checkout; stable check names that branch protection can require; a least-privilege workflow with one third-party action; a first run whose evidence is honest about what executed.

**Non-Goals:** A macOS runner; a lint job; a release or UF2-publishing workflow; a Cargo cache (neither `target/` nor the registry); any change to Rust, C, fixture or specification files; claiming that the workflow file establishes merge protection.

## Decisions

### D1. One workflow, two jobs, the gates called directly

`.github/workflows/ci.yml` triggers on `pull_request` to `main`, which gates merges, and on `push` to `main`, which keeps every commit on the default branch verified. The `host` job is a matrix over `ubuntu-24.04` and `windows-latest` with `fail-fast: false`, so one host's failure never cancels the other's evidence. Each matrix entry runs all four gates as plain `run` steps.

The shape:

```yaml
name: CI
on:
  pull_request: { branches: [main] }
  push: { branches: [main] }
permissions: { contents: read }
jobs:
  host:
    name: host (${{ matrix.os }})
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-24.04, windows-latest]
        include:
          - os: ubuntu-24.04
            tmpdir: /tmp
    runs-on: ${{ matrix.os }}
    timeout-minutes: 60
    steps:
      - uses: actions/checkout@v5.1.0
        with: { persist-credentials: false }
      - run: |
          rustup toolchain install 1.100.0 --profile minimal --component rustfmt,clippy
          rustup default 1.100.0
      - run: cargo fmt --check
      - run: cargo clippy --workspace --all-targets --locked -- -D warnings
      - run: cargo test --workspace --locked
        env: { TMPDIR: ${{ matrix.tmpdir }} }
      - run: cargo doc --workspace --no-deps --document-private-items --locked
  firmware:
    runs-on: ubuntu-24.04
    timeout-minutes: 30
    steps:
      - uses: actions/checkout@v5.1.0
        with:
          submodules: recursive
          persist-credentials: false
      - run: |
          sudo apt-get update
          sudo apt-get install -y --no-install-recommends \
            gcc-arm-none-eabi libnewlib-arm-none-eabi libstdc++-arm-none-eabi-newlib
      - run: cmake -S firmware -B build -DPICO_BOARD=hand_rp2354b -DPICO_NO_PICOTOOL=1
      - run: cmake --build build -j
```

Why each part:

- **Gates in every matrix entry, no wrapper.** `test-verification` requires the commands themselves; a script would add a runtime the specification excludes. Running `cargo fmt --check` on Windows as well is deliberate: it shows that the Windows checkout's worktree bytes (LF, per `.gitattributes`) satisfy rustfmt.
- **`--locked` on clippy, test and doc.** CI builds exactly the committed `Cargo.lock`; a lockfile that would change fails instead of being rewritten. `cargo fmt` takes no such flag.
- **No `paths` filter.** A filtered-out workflow leaves a required check pending, which blocks merges for the wrong reason.
- **`pull_request`, never `pull_request_target`.** The latter would run a fork's code with a write-capable token.
- **`permissions: contents: read` at workflow level**, with no job raising it.
- **No `continue-on-error`, no retry wrappers.** A failed run stays failed; re-running is a human decision, and the specification says a successful retry does not replace a required native check.
- **`timeout-minutes` 60 and 30.** The provider default is 360 minutes and `doc/testing.md` states there is no whole-workspace watchdog, so a hung test would otherwise hold a runner for six hours. A job timeout kills the run, so an incomplete run cannot be mistaken for a pass; it is the provider's backstop, not a harness guarantee. Both values are upper bounds to be corrected from the first run's durations.
- **One explicit job name.** `name: host (${{ matrix.os }})` keeps that job's name to the operating system alone rather than every matrix key. The `firmware` job needs no `name`: its id is already its job name. GitHub reports each check as the workflow name, a slash and the job name, so the checks are `CI / host (ubuntu-24.04)`, `CI / host (windows-latest)` and `CI / firmware`; those are the names branch protection requires.

### D2. Runner choice and the root-uid constraint

GitHub-hosted Linux runners execute steps as the non-root `runner` user. That is what the Linux suites need: `doc/testing.md` records that a permission-based case (`an_unreadable_image_is_refused`) only discloses its skipped refusal when the test process is root, because the kernel exempts root from the permission checks such cases are built on. The `host` job therefore must not use `container:` (container jobs run as root) and must not `sudo` any Cargo command.

`TMPDIR=/tmp` is set on Linux only, through a matrix `include`; the Windows entry leaves it empty, where `std::env::temp_dir()` ignores it. This matches `doc/testing.md`: short Unix-socket paths on Linux, native defaults elsewhere.

The firmware job pins `ubuntu-24.04` rather than `ubuntu-latest`, because its `apt` package set is part of the job's contract. The host jobs use the same Linux label for one label to reason about; `windows-latest` is used because the year-specific Windows label is not verified here.

### D3. Toolchain: preinstalled rustup with a pinned version

The runner images ship `rustup`, so the job installs `1.100.0` with `--profile minimal --component rustfmt,clippy` and makes it the default. The pin is what keeps a new clippy lint from failing `-D warnings` on unrelated pull requests; `test-verification` already records a test helper that had to be adapted to current clippy. The version is bumped deliberately, never by drift.

Rejected: a third-party toolchain action (extra supply-chain surface for one version pin); an unpinned `stable` (the drift above); adding `rust-toolchain.toml` (`doc/design.md` says the repository intentionally uses the host's default toolchain, and a tracked pin would change every developer's toolchain).

The pin is a CI choice, not a declared floor. The missing `rust-version` field that `doc/design.md` describes is a pre-existing gap; this change does not touch `Cargo.toml` or `doc/design.md`.

### D4. Firmware job: pinned submodules, documented command

- **`submodules: recursive`.** It covers the five `firmware/lib/*` submodules and pico-sdk's nested `lib/tinyusb`. `dap.cmake`'s pinned-commit check at configure time guards against a submodule left on the wrong commit, and a successful link is the proof that `lib/tinyusb` was fetched.
- **Default checkout depth.** The job keeps the default depth-1 checkout. A depth-1 checkout carries no tags, so at a commit reachable from an `fw-v*` tag configure would derive `0.1.0+<sha>` where `firmware-version` names the tagged describe form. Nothing observes that today: the job is compile-only, nothing consumes `HAND_FW_VERSION`, and no `fw-v*` tag exists. `fetch-depth: 0` is added with whatever first publishes a firmware built in CI.
- **The documented build command.** `cmake --build build -j`, as `AGENTS.md`, `README.md` and `firmware/README.md` write it. An out-of-memory build on a hosted runner, if one happens, is the observation that justifies bounding the parallelism.
- **Compile only.** `-DPICO_NO_PICOTOOL=1` keeps `picotool` out of the job; no UF2 is produced or published. The release publisher owns that.

### D5. One third-party action, referenced by semantic version

Only `actions/checkout` is used, referenced as `actions/checkout@v5.1.0`. Ruling (human, 2026-12-11): the action is referenced by its semantic version tag, not by a commit SHA, so the reference names a release a person can read and bump. On 2026-12-11 `git ls-remote` resolves that tag to `fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09`; the apply step checks that the tag exists rather than re-resolving it.

`persist-credentials: false` on every checkout: no step pushes or fetches private content, and the build and test steps execute repository and submodule build scripts, which have no need for the token.

### D6. Documentation

- `AGENTS.md` line 51 ("CI builds the firmware and runs nothing else") becomes false and is replaced with what the pipeline runs. The surrounding statements stay: local success does not prove required-check protection and authorizes no commit, push, merge or archive.
- Untouched: `README.md`, `doc/testing.md`, `doc/design.md`, every specification.

### D7. Verification boundary

Locally verifiable: the workflow parses and the diff is clean. The change edits no Rust or C source, so the four workspace gates would verify the unchanged checkout rather than the change; they are not run for it.

Not locally verifiable: any GitHub Actions run, the Windows job, the firmware job (no initialized submodules here) and branch protection. These need a pushed branch and repository-admin settings, so they are human-owned tasks, and until they are done the protected-gate requirement stays not verified.

## Risks / Trade-offs

- The Windows job fails on its first run (ConPTY, named pipes, path limits, timing under a slower disk, checkout line endings) → treat it as new evidence: fix the workflow if the workflow is at fault, otherwise report the failing suite. No test skip, budget inflation or product change is in this change's scope.
- A nested submodule is missed or left on the wrong commit → configure fails at `dap.cmake`'s pinned-commit check, or the link fails without `lib/tinyusb`; either shows up in the first run.
- Submodules are cloned deeper than `.gitmodules` intends → a cost only; if the checkout step becomes the job's slow part, bound the depth explicitly.
- The pinned toolchain or runner labels go stale → both are deliberate one-line bumps; a retired label fails loudly rather than silently changing the environment.
- A timed-out run looks like a missing check → it is reported as failed, never as a pass; no retry wrapper turns it into one.
- Superseded pull-request runs each run to completion → accepted; `concurrency` with `cancel-in-progress` is the one-line fix if that ever costs money or queue slots.
- The `v5.1.0` tag is re-pointed or withdrawn → a run fails or changes on an unchanged diff; bump the tag, or pin a commit SHA for that job.
- Three jobs per pull request and per push to `main` cost runner minutes, Windows being the slowest → accepted; macOS, the expensive runner, is not added.

## Migration Plan

1. Add `.github/workflows/ci.yml` and the `AGENTS.md` edit on the branch; check locally that the file parses and `git diff --check` is clean.
2. With explicit authorization, push the branch or open a pull request so the workflow runs; record the run URL, each job's conclusion and duration, and confirm the Windows suites really executed.
3. The repository administrator adds a branch protection rule on `main` requiring `CI / host (ubuntu-24.04)`, `CI / host (windows-latest)` and `CI / firmware`.
