# Proposal

## Why

The single GitHub Actions workflow runs both jobs on every pull request and every push to main, but the two halves — the host Rust workspace and the board firmware — rarely change together. A firmware-only change pays for the two-OS host gate matrix, and a host-only change pays for the ARM toolchain install, pinned-submodule fetch and firmware compile it cannot affect. Recent history (host tests, license/readme chores, firmware integration) shows the waste on most pipelines.

## What Changes

- Split `.github/workflows/ci.yml` into two workflows: `.github/workflows/host.yml` and `.github/workflows/firmware.yml`.
- Scope each workflow's triggers with GitHub's native `paths` filter:
  - `host.yml` runs only when `host/**`, the repository-root `Cargo.toml`/`Cargo.lock` manifests or `host.yml` itself change.
  - `firmware.yml` runs only when `firmware/**` or `firmware.yml` itself change.
- Move both job definitions verbatim: the host gate matrix (fmt, clippy, tests, doc on native Windows and Linux) and the firmware compile job keep their exact commands, images and options. No gate is added, removed or weakened.
- Accept that changes touching only `openspec/`, `.gitmodules`, documentation or license files trigger neither workflow.
- Leave the GitLab pipeline untouched.

## Capabilities

### New Capabilities

- `ci-pipeline`: The GitHub Actions pipelines run each half's verification only when that half's inputs changed, with unresolvable change sets failing open (running everything) rather than silently skipping.

### Modified Capabilities

<!-- None: the host workflow continues to execute the workspace gates on native
     Windows and Linux required by test-verification, and the firmware compile
     job keeps its mcu-target board configuration. No existing requirement text
     changes. -->

## Impact

- `.github/workflows/`: `ci.yml` is replaced by `host.yml` and `firmware.yml`; no other file under `.github/`.
- No Rust, firmware, OpenSpec fixture or dependency changes; job bodies move verbatim.
- Observable only through GitHub trigger behavior: on service-side runs, roughly half the pipelines run one workflow instead of both; locally nothing changes. No required checks are configured today, so skipped workflows cannot stall merges.
