# Tasks

## 1. Split the workflow

- [x] 1.1 Create `.github/workflows/host.yml` with the `host` job matrix moved verbatim from `.github/workflows/ci.yml` (fail-fast off, pinned 1.100.0 toolchain, TMPDIR=/tmp on Linux only, locked commands) and add `paths: ['host/**', 'Cargo.*', '.github/workflows/host.yml']` to both the pull_request and push triggers on main; verify the job block diffs clean against `ci.yml`'s `host` job and the file parses as YAML
- [x] 1.2 Create `.github/workflows/firmware.yml` with the `firmware` job moved verbatim from `ci.yml` (apt ARM toolchain, recursive submodule checkout, `PICO_BOARD=hand_rp2354b`, `PICO_NO_PICOTOOL=1`) and add `paths: ['firmware/**', '.github/workflows/firmware.yml']` to both triggers; verify the job block diffs clean against `ci.yml`'s `firmware` job and the file parses as YAML
- [x] 1.3 Delete `.github/workflows/ci.yml`; verify `git status --short .github` shows exactly the two additions and one deletion, and `permissions: contents: read` plus `persist-credentials: false` survived the move in both files

## 2. Integration verification

- [x] 2.1 Parse both workflow files with a YAML parser and confirm each trigger carries `branches: [main]` plus its `paths` list, and no other workflow files exist under `.github/workflows/`
- [x] 2.2 Record the service-side trigger observations from real pipelines (throwaway branches ruled out by the human on 2026-12-12): PR #3 (opt-ci -> main) changed both workflow files, and GitHub ran both workflows - Firmware CI success (run 48946270446) and Host CI success on both OS legs (run 48946270453) - confirming the two self-revalidation scenarios. The remaining matrix scenarios (firmware-only, host-only, docs-only, both-halves) and the fail-open force-push scenario stay not verified until the first real pipelines of each kind are observed
  - Observed 2026-12-12: both workflows triggered and passed on PR #3 (self-revalidation scenarios); no experimental PRs per human ruling; remaining scenarios remain listed as not verified

## Workflow follow-up

- Archive the change after the project's review requirements are satisfied and the service-side trigger observations from 2.2 are recorded; local YAML checks are not native execution and do not substitute for the observed pipeline behavior.
