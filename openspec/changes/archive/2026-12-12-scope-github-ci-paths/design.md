# Design

## Context

`.github/workflows/ci.yml` (added in 238bc30) has two jobs — `host`, a fail-fast-off matrix over ubuntu-24.04 and windows-latest running the workspace gates on a pinned 1.100.0 toolchain, and `firmware`, which installs the ARM toolchain with apt, checks out the pinned submodules recursively and compiles for `hand_rp2354b` with `PICO_NO_PICOTOOL=1`. Both run on every pull request to main and every push to main; triggers are unscoped. Actions are pinned to exact versions, the workflow is read-only (`permissions: contents: read`, `persist-credentials: false`), and no branch protection or required checks exist today. The GitLab pipeline (`.gitlab-ci.yml`) is out of scope.

## Goals / Non-Goals

**Goals:**

- Each workflow runs only when its half's inputs changed, using GitHub's native trigger semantics with zero custom logic.
- Job definitions move verbatim: identical commands, images, matrices and options, so `test-verification`'s native Windows/Linux gate requirements are untouched.

**Non-Goals:**

- No required-check or branch-protection setup (explicitly deferred under YAGNI).
- No concurrency groups, no new actions, no release/UF2 publishing, no GitLab changes.
- No triggering of CI for `openspec/**` or `.gitmodules` changes (explicit decision, see Risks).

## Decisions

### Two workflows with trigger-level `paths`, not a detector job

Split `ci.yml` into `host.yml` and `firmware.yml`, each with a `paths` filter on both triggers. Alternative considered and rejected: one always-running workflow whose first job computes changed files (hand-rolled `git diff` or `dorny/paths-filter`) and gates both jobs with job-level `if`. That variant's sole advantage is required-check compatibility — a skipped job still reports the check — and there are no required checks today; under YAGNI it buys a custom script (base-SHA resolution, fail-open edge cases) plus a third-party dependency the repo does not otherwise carry. GitHub's documented `paths` semantics are accurate for both trigger kinds (pull requests compare against the merge base with the target branch; pushes compare the push event's before/after range, which for a merged PR covers the whole merge) and fail open natively when a comparison cannot be computed.

**Upgrade path if required checks arrive:** `test-verification` requires native Windows execution of a protected merge gate, so this may happen. A `paths`-filtered workflow never produces its check on non-matching pull requests, and a required check that never reports blocks the merge. At that point, convert to the detector-job pattern above — one job, two outputs, `if` on each downstream job; skipped jobs satisfy required checks. The conversion is mechanical and self-contained in `.github/workflows/`.

### Path sets

- `host.yml`: `host/**`, `Cargo.*`, `.github/workflows/host.yml`. The manifests and lockfile are code inputs — a pure `cargo update` commit should revalidate — and `Cargo.*` is the only spelling that covers both root files in one pattern; the only `Cargo.*` paths at the root are `Cargo.toml` and `Cargo.lock`.
- `firmware.yml`: `firmware/**`, `.github/workflows/firmware.yml`. Submodule pointer changes are gitlinks under `firmware/lib/`, so `firmware/**` covers them. The build reads nothing outside `firmware/` (the `openspec` mention in `cmake/qcbor.cmake` is a comment).
- Each workflow lists only itself, so a change to one workflow file does not run the other half.

### Naming

`host.yml` and `firmware.yml`, symmetric with the halves the repository already maintains (AGENTS.md: host tools in `host/`, firmware in `firmware/`). `ci.yml` is retired rather than kept for the host job, so the two files read as peers, not as a primary and an addendum.

## Risks / Trade-offs

- [A required check is configured on a path-filtered workflow, and a non-matching PR hangs waiting for it] → The upgrade path above is the designed response; until required checks exist this cannot occur. Deliberate shortcut, owned here.
- [A fixture-only commit breaks the host suite and no CI runs] → `openspec/**` was excluded deliberately. Host tests read `openspec/fixtures/control-link/` in place, but in the OpenSpec workflow fixtures change together with the implementing code, which matches `host/**`; the exposure window is fixture-only commits. Re-add `openspec/**` to the host path set (one line) if this is ever observed.
- [A submodule URL swap changes only `.gitmodules`] → Excluded deliberately; submodule add/remove/path changes still move gitlinks under `firmware/**`. A URL-only swap is caught on the next firmware change.
- [A push carries several commits and only the head commit's pipeline runs] → The push event's before/after comparison covers the whole pushed range; nothing is missed.

## Migration Plan

One commit adds `host.yml` and `firmware.yml` and deletes `ci.yml`; rollback is reverting that commit. First pipelines after merge validate the behavior: a firmware-only pull request shows `firmware` running and no `host` run, and vice versa.

## Open Questions

None. The `openspec/**` and `.gitmodules` exclusions are recorded decisions, not open items.
