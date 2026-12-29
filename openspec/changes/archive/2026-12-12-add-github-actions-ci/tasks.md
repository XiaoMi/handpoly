# Tasks

This change is tooling and documentation only: `skip_specs: true`, no Rust, C, fixture or specification edits. Decisions come from `design.md` D1–D7. Tasks 4.x and 5.x need a pushed branch and repository-admin settings, so they are human-owned and stay unchecked until that evidence exists.

## 1. Workflow file

- [x] 1.1 Create `.github/workflows/ci.yml` with the `host` job as designed in D1–D3 and D5: `pull_request` and `push` on `main`, workflow-level `permissions: contents: read`, matrix `ubuntu-24.04` + `windows-latest` with `fail-fast: false`, the explicit `host (${{ matrix.os }})` name, `actions/checkout` referenced as `@v5.1.0` with no commit SHA, `rustup` pinned to 1.100.0, the four gates with `--locked` on clippy, test and doc, `TMPDIR` only on Linux, `persist-credentials: false` and `timeout-minutes: 60`. Verify: `uv run --with pyyaml python -c "import yaml; yaml.safe_load(open('.github/workflows/ci.yml'))"` exits 0 (PyYAML reads the `on` key as the boolean `true`); `git ls-remote https://github.com/actions/checkout refs/tags/v5.1.0` prints a commit; every `uses:` line is `actions/checkout@v5.1.0`; the four gate commands match D1 exactly; the file has no workflow-level `env:` block, `concurrency`, `uses: actions/cache`, `container:`, `pull_request_target`, `paths:` or `continue-on-error`.
- [x] 1.2 Add the `firmware` job as designed in D4: `ubuntu-24.04`, `submodules: recursive`, the three ARM `apt` packages, `cmake -S firmware -B build -DPICO_BOARD=hand_rp2354b -DPICO_NO_PICOTOOL=1`, `cmake --build build -j` and `timeout-minutes: 30`. Verify: the file still parses, the job carries those exact configure and build commands with no `fetch-depth` override and no `name`, and no step produces or publishes a UF2 or installs `picotool`.

## 2. Documentation

- [x] 2.1 Replace the CI sentence at `AGENTS.md` line 51 ("CI builds the firmware and runs nothing else") with what the pipeline runs: the workspace gates on native Linux and native Windows, and the firmware compile. Verify: `git diff AGENTS.md` changes only that sentence and keeps the neighbouring statements that local success does not prove required-check protection and authorizes no commit, push, merge or archive.

## 3. Local verification

- [x] 3.1 Review the whole diff. Verify: `git diff --check` is clean, `openspec validate add-github-actions-ci --strict` exits 0, and the change's own edits are only `.github/workflows/ci.yml`, `AGENTS.md` and this change's planning artifacts.

No Cargo gate runs locally for this change: it edits no Rust or C source, so those gates would verify the unchanged checkout rather than the change. They first run in 4.1 on both hosts, the firmware job included, and they remain not verified until then.

## 4. First run on GitHub (needs explicit authorization to push)

- [ ] 4.1 With the user's explicit authorization, push the branch or open a pull request so the workflow runs, then record the run URL, the tested commit, and the conclusion and duration of `host (ubuntu-24.04)`, `host (windows-latest)` and `firmware`. Verify: the run exists for the tested commit, and each job's conclusion and duration are reported.
- [ ] 4.2 Read the Windows job's log and confirm the Windows suites executed natively. Verify: the log shows the `windows_attach`, `windows_console`, `windows_daemon`, `windows_device`, `windows_skill`, `windows_endpoint` and `windows_slow_dispatch` test binaries running their cases and passing; a compile-only or skipped run is not accepted as verification.
- [ ] 4.3 Read the firmware job's log. Verify: configure and build succeed, which requires the nested `lib/tinyusb` and the pinned `lib/debugprobe` commit. A configure or build failure is triaged under 4.4.
- [ ] 4.4 If a job fails, triage it inside this change's boundary: fix the workflow when the workflow is at fault, otherwise report the failing suite with its log. No test skip, budget inflation, product change or specification change is made to turn a job green. Verify: the final report names each job's outcome, and any unresolved failure is described as not verified.

## 5. Branch protection (repository administrator)

- [ ] 5.1 Add a branch protection rule on `main` that requires the checks `CI / host (ubuntu-24.04)`, `CI / host (windows-latest)` and `CI / firmware` to pass (GitHub prefixes each job name with the workflow name). Verify: the rule lists exactly those three check names, each with the `CI / ` prefix. Until the rule is in place and a run has passed on it, the protected-gate requirement in `openspec/specs/test-verification/spec.md` stays not verified.

## Workflow follow-up

- No commit, push, merge or archive without explicit user instruction; a green first run alone does not establish required-check protection.
- The three recorded assumptions in `proposal.md` — no macOS runner, no lint job, toolchain 1.100.0 — are the user's to confirm or change before apply.
